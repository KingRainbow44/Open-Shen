//! Quests are a peer crate, so state reads go through player-core's registered conds.

use open_shen_player_core::basic::cond::{self, CondKey, CondKind};

use super::{Cx, id_set};
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::WatcherConfig;

/// Official `FinishQuestAndWatcher`: 1 once every quest in p0 is finished, each counted once.
pub(super) fn finish_quest_and(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::QuestFinished { quest_id } = *event else {
        return None;
    };
    if !id_set(config, 0).contains(&quest_id.0) {
        return None;
    }
    all_finished(cx, config, CondKind::QuestFinished)
}

pub(super) fn finish_quest_and_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    all_finished(cx, config, CondKind::QuestFinished)
}

/// Official `FinishQuestOrWatcher`: 1 per listed quest finished.
pub(super) fn finish_quest_or(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::QuestFinished { quest_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&quest_id.0)
        .then_some(Step::Add(1))
}

/// Runs only at 0 and adds every listed quest already finished, so it can pass 1, as official.
pub(super) fn finish_quest_or_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    finished_count(cx, config, CondKind::QuestFinished)
}

pub(super) fn finish_parent_and(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ParentQuestFinished { main_id } = *event else {
        return None;
    };
    if !id_set(config, 0).contains(&main_id.0) {
        return None;
    }
    all_finished(cx, config, CondKind::MainQuestFinished)
}

pub(super) fn finish_parent_and_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    all_finished(cx, config, CondKind::MainQuestFinished)
}

pub(super) fn finish_parent_or(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ParentQuestFinished { main_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&main_id.0)
        .then_some(Step::Add(1))
}

pub(super) fn finish_parent_or_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    finished_count(cx, config, CondKind::MainQuestFinished)
}

/// Official keeps the done ids in `var_map_`; quests stay finished, so state says the same.
fn all_finished(cx: &Cx, config: &WatcherConfig, kind: CondKind) -> Option<Step> {
    let ids = id_set(config, 0);
    let all = !ids.is_empty() && ids.iter().all(|&id| finished(cx, kind, id));
    all.then_some(Step::Max(1))
}

fn finished_count(cx: &Cx, config: &WatcherConfig, kind: CondKind) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }
    let count = id_set(config, 0)
        .into_iter()
        .filter(|&id| finished(cx, kind, id))
        .count();
    (count > 0).then_some(Step::Add(count as u32))
}

fn finished(cx: &Cx, kind: CondKind, id: u32) -> bool {
    let key = CondKey {
        kind,
        params: [id, 0],
    };
    cond::eval(cx.world, cx.player, key)
}

/// Official `DailyTaskWatcher`: every rewarded or withheld commission, params unread.
pub(super) fn daily_task(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::DailyTaskFinished).then_some(Step::Add(1))
}

/// Official `RandTaskWatcher`: every paid random task, params unread.
pub(super) fn rand_task(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::RandTaskFinished).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::QuestId;

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Achievement, 1);

    fn finish(harness: &mut Harness, quest: u32) {
        harness.finish_quest(QuestId(quest));
        harness.feed(WatcherEvent::QuestFinished {
            quest_id: QuestId(quest),
        });
    }

    #[test]
    fn finish_quest_and_counts_each_listed_quest_once() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::FinishQuestAnd,
            ["11,12", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        finish(&mut harness, 11);
        finish(&mut harness, 11);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        finish(&mut harness, 12);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn finish_quest_or_finishes_on_any_listed_quest() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::FinishQuestOr,
            ["11,12", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        finish(&mut harness, 12);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn an_and_watcher_added_after_its_quests_finished_is_done_at_once() {
        let mut harness = Harness::new();
        harness.finish_quest(QuestId(11));

        harness.add(
            ID,
            &config(
                WatcherTriggerType::FinishQuestAnd,
                ["11", "", "", "", ""],
                1,
            ),
        );

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn daily_task_counts_every_finished_commission() {
        let mut harness = Harness::new();
        harness.add(
            ID,
            &config(WatcherTriggerType::DailyTask, ["", "", "", "", ""], 4),
        );

        harness.feed(WatcherEvent::DailyTaskFinished);
        harness.feed(WatcherEvent::DailyTaskFinished);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn rand_task_counts_every_paid_random_task() {
        let mut harness = Harness::new();
        harness.add(
            ID,
            &config(WatcherTriggerType::RandTask, ["", "", "", "", ""], 3),
        );

        harness.feed(WatcherEvent::RandTaskFinished);
        harness.feed(WatcherEvent::DailyTaskFinished);
        harness.feed(WatcherEvent::RandTaskFinished);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }
}
