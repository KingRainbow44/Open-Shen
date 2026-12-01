//! Contents on another quest's or main's state, the parent's quest vars and the global vars.

use std::cmp::Ordering;

use open_shen_resources::QuestContent;
use open_shen_types::{MainQuestId, QuestId};

use super::{ContentCx, ContentEvent, Step, first_is};
use crate::api::{parent_state, state};
use crate::state::{ParentQuestState, QuestState};
use crate::tables;
use crate::vars::{parent_var, quest_global_var};

/// `params[0]` names a quest, `params[1]` a state code.
fn named(content: &QuestContent) -> Option<(QuestId, i64)> {
    let [quest, want, ..] = content.params[..] else {
        return None;
    };
    Some((QuestId(u32::try_from(quest).ok()?), want))
}

fn state_changed(content: &QuestContent, event: &ContentEvent, equal: bool) -> Option<Step> {
    let ContentEvent::QuestState { quest, state } = *event else {
        return None;
    };
    let (named, want) = named(content)?;
    let is = i64::from(state.code()) == want;
    (named == quest && is == equal).then_some(Step::Set(1))
}

fn state_holds(cx: &ContentCx, content: &QuestContent, equal: bool) -> Option<u32> {
    let (quest, want) = named(content)?;
    let is = i64::from(state(cx.world, cx.player, quest).code()) == want;
    (is == equal).then_some(1)
}

pub(super) fn quest_state_equal(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    state_changed(content, event, true)
}

pub(super) fn quest_state_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    state_holds(cx, content, true)
}

pub(super) fn quest_state_not_equal(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    state_changed(content, event, false)
}

pub(super) fn quest_state_not_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    state_holds(cx, content, false)
}

/// `params[0]` names a main, `params[1]` a parent state code.
fn named_main(content: &QuestContent) -> Option<(MainQuestId, i64)> {
    let [main, want, ..] = content.params[..] else {
        return None;
    };
    Some((MainQuestId(u32::try_from(main).ok()?), want))
}

/// Recovered: `QUEST_STATE_EQUAL` on a main's state instead of a quest's.
pub(super) fn parent_quest_state_equal(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::ParentQuestState { main, state } = *event else {
        return None;
    };
    let (named, want) = named_main(content)?;
    (named == main && i64::from(state.code()) == want).then_some(Step::Set(1))
}

/// A main with no record reads `None`, as official `getQuestState` reads a quest without one.
pub(super) fn parent_quest_state_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (main, want) = named_main(content)?;
    let state = parent_state(cx.world, cx.player, main).unwrap_or(ParentQuestState::None);
    (i64::from(state.code()) == want).then_some(1)
}

/// Assumed, refresh only: `param_str` a `QuestPlaceConfigData` place, never moved by an event.
pub(super) fn place_occupied(_: &ContentCx, _: &QuestContent, _: &ContentEvent) -> Option<Step> {
    None
}

pub(super) fn place_occupied_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    occupied(cx, content).map(u32::from)
}

pub(super) fn place_not_occupied(
    _: &ContentCx,
    _: &QuestContent,
    _: &ContentEvent,
) -> Option<Step> {
    None
}

pub(super) fn place_not_occupied_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    occupied(cx, content).map(|taken| u32::from(!taken))
}

/// A place is taken while a step it lists is running.
fn occupied(cx: &ContentCx, content: &QuestContent) -> Option<bool> {
    let place: u32 = content.param_str.trim().parse().ok()?;
    let data = tables(cx.world);
    let row = data.quest().places.get(place)?;

    let running = |&quest: &QuestId| state(cx.world, cx.player, quest) == QuestState::Unfinished;
    Some(row.quests.iter().any(running))
}

pub(super) fn add_quest_progress(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::AddProgress { id, count } = *event else {
        return None;
    };
    first_is(content, id).then_some(Step::Add(count))
}

/// Official `onQuestVarUpdate` moves only its own parent's contents, and only to 1.
fn quest_var(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
    want: Ordering,
) -> Option<Step> {
    let ContentEvent::QuestVar { main } = *event else {
        return None;
    };
    let [index, value, ..] = content.params[..] else {
        return None;
    };
    let have = parent_var(cx.world, cx.player, main, index)?;
    (main == cx.main && i64::from(have).cmp(&value) == want).then_some(Step::Set(1))
}

pub(super) fn quest_var_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    quest_var(cx, content, event, Ordering::Equal)
}

pub(super) fn quest_var_greater(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    quest_var(cx, content, event, Ordering::Greater)
}

pub(super) fn quest_var_less(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    quest_var(cx, content, event, Ordering::Less)
}

/// Recovered: `QUEST_VAR_EQUAL` with `!=`.
pub(super) fn quest_var_not_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::QuestVar { main } = *event else {
        return None;
    };
    let [index, value, ..] = content.params[..] else {
        return None;
    };
    let have = parent_var(cx.world, cx.player, main, index)?;
    (main == cx.main && i64::from(have) != value).then_some(Step::Set(1))
}

/// Official `isQuestGlobalVarParamMatch`; the event's own params are ignored.
fn global_holds(cx: &ContentCx, content: &QuestContent, want: Ordering) -> Option<bool> {
    let [key, value, ..] = content.params[..] else {
        return None;
    };
    let have = u32::try_from(key).map_or(0, |key| quest_global_var(cx.world, cx.player, key));
    Some(i64::from(have).cmp(&value) == want)
}

fn global_changed(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
    want: Ordering,
) -> Option<Step> {
    let ContentEvent::GlobalVar = event else {
        return None;
    };
    global_holds(cx, content, want)?.then_some(Step::Set(1))
}

pub(super) fn global_var_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    global_changed(cx, content, event, Ordering::Equal)
}

pub(super) fn global_var_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    global_holds(cx, content, Ordering::Equal).map(u32::from)
}

pub(super) fn global_var_greater(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    global_changed(cx, content, event, Ordering::Greater)
}

pub(super) fn global_var_greater_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    global_holds(cx, content, Ordering::Greater).map(u32::from)
}

pub(super) fn global_var_less(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    global_changed(cx, content, event, Ordering::Less)
}

pub(super) fn global_var_less_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    global_holds(cx, content, Ordering::Less).map(u32::from)
}

/// Recovered: `QUEST_GLOBAL_VAR_EQUAL` with `!=`.
pub(super) fn global_var_not_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::GlobalVar = event else {
        return None;
    };
    global_differs(cx, content)?.then_some(Step::Set(1))
}

pub(super) fn global_var_not_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    global_differs(cx, content).map(u32::from)
}

fn global_differs(cx: &ContentCx, content: &QuestContent) -> Option<bool> {
    global_holds(cx, content, Ordering::Equal).map(|equal| !equal)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::QuestContentType;

    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        BRANCH_AND_QUEST, BRANCH_QUEST, BRANCH_VAR, EMPTY_PLACE, Harness, MAIN, NEXT, QUEST,
        QUEST_PLACE, SIDE_VAR, content,
    };
    use crate::vars::{VarOp, VarWrite, set_global_var, write_quest_vars};

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    #[test]
    fn add_quest_progress_adds_its_count_to_the_matching_id() {
        let harness = Harness::with_live_quest();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let progress = content(QuestContentType::AddQuestProgress, &[100005, 0]);
        let added = |id, count| ContentEvent::AddProgress { id, count };

        assert_eq!(
            add_quest_progress(&cx, &progress, &added(100005, 2)),
            Some(Step::Add(2))
        );
        assert_eq!(add_quest_progress(&cx, &progress, &added(100006, 1)), None);
    }

    #[test]
    fn a_place_is_occupied_while_a_step_it_lists_runs_and_never_when_it_lists_none() {
        let mut harness = Harness::new();
        let at = |kind, place: u32| QuestContent {
            param_str: place.to_string().into(),
            ..content(kind, &[0, 0])
        };
        let taken = at(QuestContentType::PlaceOccupied, QUEST_PLACE);
        let free = at(QuestContentType::PlaceNotOccupied, QUEST_PLACE);
        let empty = at(QuestContentType::PlaceNotOccupied, EMPTY_PLACE);
        let unknown = at(QuestContentType::PlaceOccupied, 1);
        let before = (
            place_occupied_now(&cx(&harness), &taken),
            place_not_occupied_now(&cx(&harness), &free),
        );

        harness.push(QuestOp::Accept {
            quest: QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        assert_eq!(before, (Some(0), Some(1)));
        assert_eq!(place_occupied_now(&cx(&harness), &taken), Some(1));
        assert_eq!(place_not_occupied_now(&cx(&harness), &free), Some(0));
        assert_eq!(place_not_occupied_now(&cx(&harness), &empty), Some(1));
        assert_eq!(place_occupied_now(&cx(&harness), &unknown), None);
        assert_eq!(
            place_occupied(&cx(&harness), &taken, &ContentEvent::GlobalVar),
            None
        );
    }

    #[test]
    fn global_var_not_equal_sets_and_refreshes_while_the_var_differs() {
        let mut harness = Harness::with_live_quest();
        let differs = content(QuestContentType::QuestGlobalVarNotEqual, &[1403201, 1]);
        let bare = content(QuestContentType::QuestGlobalVarNotEqual, &[1403201]);
        let global = ContentEvent::GlobalVar;
        let state = ContentEvent::QuestState {
            quest: QUEST,
            state: QuestState::Finished,
        };

        assert_eq!(global_var_not_equal_now(&cx(&harness), &differs), Some(1));
        assert_eq!(
            global_var_not_equal(&cx(&harness), &differs, &global),
            Some(Step::Set(1))
        );
        assert_eq!(global_var_not_equal(&cx(&harness), &differs, &state), None);
        assert_eq!(global_var_not_equal_now(&cx(&harness), &bare), None);

        set_global_var(&mut harness.world, harness.player, 1403201, 1);

        assert_eq!(global_var_not_equal_now(&cx(&harness), &differs), Some(0));
        assert_eq!(global_var_not_equal(&cx(&harness), &differs, &global), None);
    }

    #[test]
    fn an_or_branch_step_fails_once_its_second_var_leaves_the_branch_and_an_and_one_stays() {
        let mut harness = Harness::new();
        set_global_var(&mut harness.world, harness.player, BRANCH_VAR, 2);
        harness.settle();
        for quest in [BRANCH_QUEST, BRANCH_AND_QUEST] {
            harness.push(QuestOp::Accept {
                quest,
                source: AcceptSource::Gm,
                gate: Gate::Skip,
            });
        }

        let now = |harness: &Harness, quest| state(&harness.world, harness.player, quest);
        let on_branch = now(&harness, BRANCH_QUEST);

        set_global_var(&mut harness.world, harness.player, SIDE_VAR, 1);
        harness.settle();

        assert_eq!(on_branch, QuestState::Unfinished);
        assert_eq!(now(&harness, BRANCH_QUEST), QuestState::Failed);
        assert_eq!(now(&harness, BRANCH_AND_QUEST), QuestState::Unfinished);
    }

    #[test]
    fn quest_var_not_equal_moves_on_its_own_parents_var_differing() {
        let mut harness = Harness::with_live_quest();
        let differs = content(QuestContentType::QuestVarNotEqual, &[0, 1]);
        let own = ContentEvent::QuestVar { main: MAIN };
        let other = ContentEvent::QuestVar {
            main: MainQuestId(MAIN.0 + 1),
        };

        assert_eq!(
            quest_var_not_equal(&cx(&harness), &differs, &own),
            Some(Step::Set(1))
        );
        assert_eq!(quest_var_not_equal(&cx(&harness), &differs, &other), None);

        let one = VarWrite {
            index: 0,
            value: 1,
            op: VarOp::Set,
        };
        write_quest_vars(&mut harness.world, harness.player, MAIN, &[one]).unwrap();

        assert_eq!(quest_var_not_equal(&cx(&harness), &differs, &own), None);
    }

    #[test]
    fn quest_state_equal_completes_when_the_named_quest_finishes() {
        let harness = Harness::with_live_quest();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: NEXT,
            main: MAIN,
            start_game_minutes: 0,
        };
        let done = content(QuestContentType::QuestStateEqual, &[i64::from(QUEST.0), 3]);
        let not_done = content(
            QuestContentType::QuestStateNotEqual,
            &[i64::from(QUEST.0), 3],
        );
        let finished = ContentEvent::QuestState {
            quest: QUEST,
            state: QuestState::Finished,
        };
        let started = ContentEvent::QuestState {
            quest: QUEST,
            state: QuestState::Unfinished,
        };

        assert_eq!(quest_state_equal_now(&cx, &done), None);
        assert_eq!(quest_state_not_equal_now(&cx, &not_done), Some(1));
        assert_eq!(quest_state_equal(&cx, &done, &finished), Some(Step::Set(1)));
        assert_eq!(quest_state_equal(&cx, &done, &started), None);
        assert_eq!(
            quest_state_not_equal(&cx, &not_done, &started),
            Some(Step::Set(1))
        );
        assert_eq!(quest_state_not_equal(&cx, &not_done, &finished), None);
    }

    #[test]
    fn parent_quest_state_equal_moves_on_its_main_reaching_the_state() {
        let harness = Harness::new();
        let finished = content(
            QuestContentType::ParentQuestStateEqual,
            &[i64::from(MAIN.0), 1],
        );
        let changed = |main, state| ContentEvent::ParentQuestState { main, state };
        let other = MainQuestId(MAIN.0 + 1);

        assert_eq!(
            parent_quest_state_equal(
                &cx(&harness),
                &finished,
                &changed(MAIN, ParentQuestState::Finished)
            ),
            Some(Step::Set(1))
        );
        assert_eq!(
            parent_quest_state_equal(
                &cx(&harness),
                &finished,
                &changed(MAIN, ParentQuestState::Failed)
            ),
            None
        );
        assert_eq!(
            parent_quest_state_equal(
                &cx(&harness),
                &finished,
                &changed(other, ParentQuestState::Finished)
            ),
            None
        );
    }

    #[test]
    fn parent_quest_state_equal_reads_an_absent_main_as_state_0() {
        let running = content(
            QuestContentType::ParentQuestStateEqual,
            &[i64::from(MAIN.0), 0],
        );
        let finished = content(
            QuestContentType::ParentQuestStateEqual,
            &[i64::from(MAIN.0), 1],
        );

        let fresh = Harness::new();
        assert_eq!(parent_quest_state_equal_now(&cx(&fresh), &running), Some(1));
        assert_eq!(parent_quest_state_equal_now(&cx(&fresh), &finished), None);

        let live = Harness::with_live_quest();
        assert_eq!(parent_quest_state_equal_now(&cx(&live), &running), Some(1));
        assert_eq!(parent_quest_state_equal_now(&cx(&live), &finished), None);

        let done = Harness::with_finished_parent();
        assert_eq!(parent_quest_state_equal_now(&cx(&done), &running), None);
        assert_eq!(parent_quest_state_equal_now(&cx(&done), &finished), Some(1));
    }
}
