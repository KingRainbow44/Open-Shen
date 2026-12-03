//! Assumed contents on what the post-3.4 execs record in `ExecState`, and on quest checks.

use open_shen_resources::QuestContent;

use super::{ContentCx, ContentEvent, Step, first_is};
use crate::exec_state::{ExecState, SceneryState};

type Holds = fn(&ExecState, &QuestContent) -> Option<bool>;

/// `[101001, 0]`, the 7.2 client's `QuestSceneryState` code in `param_str`.
pub(super) fn scenery_state_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    changed(cx, content, event, scenery_holds)
}

pub(super) fn scenery_state_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    holds_now(cx, content, scenery_holds)
}

/// `[6, 3]`: a `QuestAbyssWarLevelExcelConfigData` level, then its state.
pub(super) fn abyss_war_level_state_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    changed(cx, content, event, level_holds)
}

pub(super) fn abyss_war_level_state_equal_now(
    cx: &ContentCx,
    content: &QuestContent,
) -> Option<u32> {
    holds_now(cx, content, level_holds)
}

/// `[20238009, 3]`: a limit region, then its state.
pub(super) fn abyss_war_limit_region_state_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    changed(cx, content, event, region_holds)
}

pub(super) fn abyss_war_limit_region_state_equal_now(
    cx: &ContentCx,
    content: &QuestContent,
) -> Option<u32> {
    holds_now(cx, content, region_holds)
}

/// `[4004, 1]` and `"10101,10107"`: every listed entry of the event unlocked (1) or not (0).
pub(super) fn events_item_status(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    changed(cx, content, event, events_item_holds)
}

pub(super) fn events_item_status_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    holds_now(cx, content, events_item_holds)
}

/// `[1005, 1]`: set to 1 once the check's filed result is the wanted one.
pub(super) fn quest_check_equal(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::QuestChecked { check_id } = *event else {
        return None;
    };
    if !first_is(content, check_id) {
        return None;
    }
    (quest_check_equal_now(cx, content)? == 1).then_some(Step::Set(1))
}

/// A check with no result reads 0, as a quest with no record reads state 0.
pub(super) fn quest_check_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let [check_id, wanted, ..] = content.params[..] else {
        return None;
    };
    let check_id = u32::try_from(check_id).ok()?;
    let record = crate::check::recorded(cx.world, cx.player, check_id);
    let have = record.map_or(0, |record| i64::from(record.is_success));
    Some(u32::from(have == wanted))
}

/// Set to 1 while it holds and never taken back, as `QUEST_GLOBAL_VAR_EQUAL`'s counter.
fn changed(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
    holds: Holds,
) -> Option<Step> {
    let ContentEvent::ExecState = event else {
        return None;
    };
    (holds_now(cx, content, holds)? == 1).then_some(Step::Set(1))
}

fn holds_now(cx: &ContentCx, content: &QuestContent, holds: Holds) -> Option<u32> {
    let empty = ExecState::default();
    let state = cx.world.get::<ExecState>(cx.player).unwrap_or(&empty);
    holds(state, content).map(u32::from)
}

fn scenery_holds(state: &ExecState, content: &QuestContent) -> Option<bool> {
    let primary = u32::try_from(*content.params.first()?).ok()?;
    let want: u32 = content.param_str.trim().parse().ok()?;
    let have = state
        .sceneries
        .get(&primary)
        .map_or(SceneryState::None, |scenery| scenery.state);

    Some(have.code() == want)
}

fn level_holds(state: &ExecState, content: &QuestContent) -> Option<bool> {
    let (level, want) = id_and_state(content)?;
    let have = state.abyss_war.levels.get(&level).copied().unwrap_or(0);
    Some(have == want)
}

fn region_holds(state: &ExecState, content: &QuestContent) -> Option<bool> {
    let (region, want) = id_and_state(content)?;
    let have = state.abyss_war.regions.get(&region).copied().unwrap_or(0);
    Some(have == want)
}

fn events_item_holds(state: &ExecState, content: &QuestContent) -> Option<bool> {
    let (event, status) = id_and_state(content)?;
    let unlocked = match status {
        0 => false,
        1 => true,
        _ => return None,
    };

    let mut all = true;
    for entry in content.param_str.split(',') {
        let entry: u32 = entry.trim().parse().ok()?;
        all &= state.events_items.contains(&(event, entry)) == unlocked;
    }

    Some(all)
}

/// `params[0]` an id, `params[1]` the state asked for.
fn id_and_state(content: &QuestContent) -> Option<(u32, u32)> {
    let [id, want, ..] = content.params[..] else {
        return None;
    };
    Some((u32::try_from(id).ok()?, u32::try_from(want).ok()?))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use open_shen_resources::QuestContentType;

    use super::*;
    use crate::exec_state::{AbyssWar, Scenery};
    use crate::state::{CheckRecord, QuestBook};
    use crate::testing::{CHECK, CHECK_MAIN, Harness, MAIN, QUEST, content};

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    fn with_text(kind: QuestContentType, params: &[i64], text: &str) -> QuestContent {
        QuestContent {
            param_str: text.into(),
            ..content(kind, params)
        }
    }

    fn record(harness: &mut Harness, state: ExecState) {
        harness.world.entity_mut(harness.player).insert(state);
    }

    #[test]
    fn scenery_state_equal_reads_the_primary_s_state_and_none_for_one_never_activated() {
        let mut harness = Harness::with_live_quest();
        let running = with_text(QuestContentType::SceneryStateEqual, &[101001, 0], "2");
        let none = with_text(QuestContentType::SceneryStateEqual, &[101001, 0], "0");
        let bad = with_text(QuestContentType::SceneryStateEqual, &[101001, 0], "x");

        assert_eq!(scenery_state_equal_now(&cx(&harness), &running), Some(0));
        assert_eq!(scenery_state_equal_now(&cx(&harness), &none), Some(1));
        assert_eq!(scenery_state_equal_now(&cx(&harness), &bad), None);

        let scenery = Scenery {
            sub_scenery: 10100102,
            state: SceneryState::Running,
        };
        record(
            &mut harness,
            ExecState {
                sceneries: BTreeMap::from([(101001, scenery)]),
                ..ExecState::default()
            },
        );

        let recorded = ContentEvent::ExecState;
        assert_eq!(scenery_state_equal_now(&cx(&harness), &running), Some(1));
        assert_eq!(scenery_state_equal_now(&cx(&harness), &none), Some(0));
        assert_eq!(
            scenery_state_equal(&cx(&harness), &running, &recorded),
            Some(Step::Set(1))
        );
        assert_eq!(scenery_state_equal(&cx(&harness), &none, &recorded), None);
        assert_eq!(
            scenery_state_equal(&cx(&harness), &running, &ContentEvent::GlobalVar),
            None
        );
    }

    #[test]
    fn the_abyss_war_contents_read_a_level_or_region_s_state_and_0_when_unset() {
        let mut harness = Harness::with_live_quest();
        let level = content(QuestContentType::AbyssWarLevelStateEqual, &[6, 3]);
        let unset = content(QuestContentType::AbyssWarLevelStateEqual, &[7, 0]);
        let region = content(
            QuestContentType::AbyssWarLimitReigonStateEqual,
            &[20238009, 3],
        );
        let short = content(QuestContentType::AbyssWarLimitReigonStateEqual, &[20238009]);
        record(
            &mut harness,
            ExecState {
                abyss_war: AbyssWar {
                    levels: BTreeMap::from([(6, 3)]),
                    regions: BTreeMap::from([(20238009, 2)]),
                    ..AbyssWar::default()
                },
                ..ExecState::default()
            },
        );
        let recorded = ContentEvent::ExecState;

        assert_eq!(
            abyss_war_level_state_equal_now(&cx(&harness), &level),
            Some(1)
        );
        assert_eq!(
            abyss_war_level_state_equal_now(&cx(&harness), &unset),
            Some(1)
        );
        assert_eq!(
            abyss_war_level_state_equal(&cx(&harness), &level, &recorded),
            Some(Step::Set(1))
        );
        assert_eq!(
            abyss_war_limit_region_state_equal_now(&cx(&harness), &region),
            Some(0)
        );
        assert_eq!(
            abyss_war_limit_region_state_equal(&cx(&harness), &region, &recorded),
            None
        );
        assert_eq!(
            abyss_war_limit_region_state_equal_now(&cx(&harness), &short),
            None
        );
    }

    #[test]
    fn events_item_status_holds_once_every_listed_entry_has_the_status() {
        let mut harness = Harness::with_live_quest();
        let unlocked = |list| with_text(QuestContentType::EventsItemStatus, &[4004, 1], list);
        let locked = with_text(QuestContentType::EventsItemStatus, &[4004, 0], "10109");
        let other = with_text(QuestContentType::EventsItemStatus, &[4004, 2], "10101");
        record(
            &mut harness,
            ExecState {
                events_items: BTreeSet::from([(4004, 10101), (4004, 10107), (4001, 10109)]),
                ..ExecState::default()
            },
        );

        let now = |content: &QuestContent| events_item_status_now(&cx(&harness), content);
        assert_eq!(now(&unlocked("10101,10107")), Some(1));
        assert_eq!(now(&unlocked("10101,10107,10109")), Some(0));
        assert_eq!(now(&locked), Some(1));
        assert_eq!(now(&other), None);
        assert_eq!(now(&unlocked("")), None);
        assert_eq!(
            events_item_status(&cx(&harness), &unlocked("10107"), &ContentEvent::ExecState),
            Some(Step::Set(1))
        );
    }

    #[test]
    fn quest_check_equal_reads_a_check_with_no_result_as_0_and_no_event_moves_it() {
        let harness = Harness::with_live_quest();
        let failed = content(QuestContentType::QuestCheckEqual, &[1005, 0]);
        let passed = content(QuestContentType::QuestCheckEqual, &[1005, 1]);
        let short = content(QuestContentType::QuestCheckEqual, &[1005]);

        assert_eq!(quest_check_equal_now(&cx(&harness), &failed), Some(1));
        assert_eq!(quest_check_equal_now(&cx(&harness), &passed), Some(0));
        assert_eq!(quest_check_equal_now(&cx(&harness), &short), None);
        assert_eq!(
            quest_check_equal(&cx(&harness), &failed, &ContentEvent::ExecState),
            None
        );
    }

    #[test]
    fn quest_check_equal_reads_the_filed_result_and_moves_on_its_own_check() {
        let mut harness = Harness::new();
        let passed = content(QuestContentType::QuestCheckEqual, &[i64::from(CHECK), 1]);
        let failed = content(QuestContentType::QuestCheckEqual, &[i64::from(CHECK), 0]);
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        let mut parent = crate::state::ParentQuest::new(CHECK_MAIN);
        let record = CheckRecord {
            is_success: true,
            ..CheckRecord::default()
        };
        parent.check_records.insert(CHECK, record);
        book.parents.insert(CHECK_MAIN, parent);

        assert_eq!(quest_check_equal_now(&cx(&harness), &passed), Some(1));
        assert_eq!(quest_check_equal_now(&cx(&harness), &failed), Some(0));
        let checked = |check_id| ContentEvent::QuestChecked { check_id };
        let step = |content, event| quest_check_equal(&cx(&harness), content, &event);
        assert_eq!(step(&passed, checked(CHECK)), Some(Step::Set(1)));
        assert_eq!(step(&failed, checked(CHECK)), None);
        assert_eq!(step(&passed, checked(CHECK + 1)), None);
    }
}
