//! Contents on another quest's state, the parent's quest vars and the global vars.

use std::cmp::Ordering;

use open_shen_resources::QuestContent;
use open_shen_types::QuestId;

use super::{ContentCx, ContentEvent, Step, first_is};
use crate::api::state;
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

#[cfg(test)]
mod tests {
    use open_shen_resources::QuestContentType;

    use super::*;
    use crate::state::QuestState;
    use crate::testing::{Harness, MAIN, NEXT, QUEST, content};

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
}
