//! Official `addWatcher`, `onWatcherProgressUpdate`, `finishAchievement` and the notifies.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{
    self as watcher, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed,
};
use open_shen_proto::game::achievement::Status as ProtoStatus;
use open_shen_proto::game::{Achievement, AchievementAllDataNotify, AchievementUpdateNotify};
use open_shen_resources::AchievementRow;
use tracing::debug;

use super::state::{AchievementId, Achievements, Entry, Status};
use crate::send_to;

pub(crate) const fn watcher_id(id: AchievementId) -> WatcherId {
    WatcherId::new(WatcherKind::Achievement, id.0)
}

/// Every unfinished, non-disused row gets its watcher; a move reloads them all dormant.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let state = world
        .get::<Achievements>(player)
        .cloned()
        .unwrap_or_default();
    for row in data.achievement().achievements.iter() {
        if row.is_disuse || state.entries.contains_key(&AchievementId(row.id)) {
            continue;
        }
        let config = WatcherConfig::new(&row.trigger_config, row.progress);
        watcher::add(world, player, watcher_id(AchievementId(row.id)), &config);
    }
}

/// Finishes at the target, then sends the achievement whatever moved it.
pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::Achievement {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let id = AchievementId(event.watcher_id.id);
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.achievement().achievements.get(id.0) else {
        debug!("progress of achievement {id:?}, which this pack lacks, ignored");
        return;
    };
    let unfinished = world
        .get::<Achievements>(player)
        .is_none_or(|state| !state.entries.contains_key(&id));

    if unfinished && event.cur >= row.progress {
        finish(world, player, row);
    }
    send_update(world, player, &[id]);
}

/// Official `finishAchievement` minus the notify, which its caller sends.
fn finish(world: &mut World, player: Entity, row: &AchievementRow) {
    let now = world.resource::<WallClock>().now();
    let entry = Entry {
        status: Status::Finished,
        finished_at_secs: (now.0 / 1000) as u32,
    };
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<Achievements>().or_default().into_mut();
    state.entries.insert(AchievementId(row.id), entry);

    if row.is_delete_watcher_after_finish {
        watcher::remove(world, player, watcher_id(AchievementId(row.id)));
    }
}

/// One `AchievementUpdateNotify` naming each id; nothing when `ids` is empty.
pub(crate) fn send_update(world: &mut World, player: Entity, ids: &[AchievementId]) {
    if ids.is_empty() {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let state = world
        .get::<Achievements>(player)
        .cloned()
        .unwrap_or_default();
    let achievement_list = ids
        .iter()
        .filter_map(|id| data.achievement().achievements.get(id.0))
        .map(|row| to_proto(world, player, row, &state))
        .collect();

    let notify = AchievementUpdateNotify {
        achievement_list,
        ..Default::default()
    };
    send_to(world, player, notify);
}

/// Rank 3400: every non-disused row, every row with an entry, the taken goals.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let state = world
        .get::<Achievements>(player)
        .cloned()
        .unwrap_or_default();
    let achievement_list = data
        .achievement()
        .achievements
        .iter()
        .filter(|row| !row.is_disuse || state.entries.contains_key(&AchievementId(row.id)))
        .map(|row| to_proto(world, player, row, &state))
        .collect();

    let notify = AchievementAllDataNotify {
        achievement_list,
        reward_taken_goal_id_list: state.taken_goals.iter().map(|goal| goal.0).collect(),
        ..Default::default()
    };
    send_to(world, player, notify);
}

/// Official `fillAchievementProto`; a finished one reports its target, its watcher may be gone.
fn to_proto(
    world: &World,
    player: Entity,
    row: &AchievementRow,
    state: &Achievements,
) -> Achievement {
    let (status, cur_progress, finish_timestamp) = match state.entries.get(&AchievementId(row.id)) {
        Some(entry) => {
            let status = ProtoStatus(entry.status.code() as i32);
            (status, row.progress, entry.finished_at_secs)
        }
        None => {
            let watcher = watcher::progress(world, player, watcher_id(AchievementId(row.id)));
            let cur = watcher.map_or(0, |progress| progress.cur);
            (ProtoStatus::UNFINISHED, cur, 0)
        }
    };

    Achievement {
        id: row.id,
        status,
        cur_progress,
        total_progress: row.progress,
        finish_timestamp,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::WatcherStatus;
    use open_shen_resources::{TriggerConfig, TypeName, WatcherTriggerType};

    use super::*;
    use crate::codex::index::tests::ORE;
    use crate::testing::{CAPPED_A, COLLECT, DISUSED, GOAL, Harness, NOW, ONE_ORE, STUCK};

    fn status(harness: &Harness, id: AchievementId) -> Option<Status> {
        harness
            .achievements()
            .entries
            .get(&id)
            .map(|entry| entry.status)
    }

    #[test]
    fn spawn_adds_a_watcher_for_every_unfinished_achievement() {
        let mut harness = Harness::new();

        assert_eq!(harness.progress(COLLECT).unwrap().total, 2);
        assert_eq!(harness.progress(STUCK).unwrap().cur, 0);
        assert!(harness.progress(DISUSED).is_none());

        harness.set_entry(CAPPED_A, Status::Finished);
        harness.run(|world, player| {
            open_shen_player_watcher::remove(world, player, watcher_id(CAPPED_A))
        });
        harness.respawn();

        assert!(harness.progress(CAPPED_A).is_none());
    }

    #[test]
    fn a_finished_watcher_marks_the_achievement_finished_once() {
        let mut harness = Harness::new();

        harness.grant(ORE, 1);
        harness.grant(ORE, 1);
        let first: Vec<AchievementUpdateNotify> = harness.sent_of();
        let entry = harness.achievements().entries[&COLLECT];
        harness.set_entry(COLLECT, Status::RewardTaken);
        harness.grant(ORE, 1);

        assert_eq!(entry.status, Status::Finished);
        assert_eq!(u64::from(entry.finished_at_secs) * 1000, NOW.0);
        let finished: Vec<_> = first
            .iter()
            .flat_map(|notify| &notify.achievement_list)
            .filter(|item| item.id == COLLECT.0 && item.status == ProtoStatus::FINISHED)
            .collect();
        assert_eq!(finished.len(), 1);
        assert_eq!(
            (finished[0].cur_progress, finished[0].total_progress),
            (2, 2)
        );
        let taken = harness.achievements().entries[&COLLECT];
        assert_eq!(taken.status, Status::RewardTaken);
        assert_eq!(taken.finished_at_secs, 1);
    }

    #[test]
    fn delete_after_finish_removes_the_watcher() {
        let mut harness = Harness::new();

        harness.grant(ORE, 1);

        assert_eq!(status(&harness, ONE_ORE), Some(Status::Finished));
        assert!(harness.progress(ONE_ORE).is_none());
        assert_eq!(
            harness.progress(COLLECT).unwrap().status,
            WatcherStatus::InProgress
        );
    }

    #[test]
    fn progress_of_a_non_achievement_watcher_is_ignored() {
        let mut harness = Harness::new();
        let config = open_shen_player_watcher::WatcherConfig::new(
            &TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::ObtainMaterialNum),
                params: [&*ORE.0.to_string(), "", "", "", ""].map(Box::from),
            },
            1,
        );
        let activity = WatcherId::new(WatcherKind::Activity, ONE_ORE.0);
        harness
            .run(|world, player| open_shen_player_watcher::add(world, player, activity, &config));
        harness.run(|world, player| {
            open_shen_player_watcher::remove(world, player, watcher_id(ONE_ORE))
        });

        harness.grant(ORE, 1);

        assert_eq!(status(&harness, ONE_ORE), None);
    }

    #[test]
    fn progress_sends_an_update_with_the_watcher_s_count() {
        let mut harness = Harness::new();

        harness.grant(ORE, 1);

        let updates: Vec<AchievementUpdateNotify> = harness.sent_of();
        let collect: Vec<&Achievement> = updates
            .iter()
            .flat_map(|notify| &notify.achievement_list)
            .filter(|item| item.id == COLLECT.0)
            .collect();
        assert_eq!(collect.len(), 1);
        assert_eq!(collect[0].status, ProtoStatus::UNFINISHED);
        assert_eq!((collect[0].cur_progress, collect[0].total_progress), (1, 2));
        assert!(
            updates
                .iter()
                .all(|notify| notify.achievement_list.len() == 1)
        );
    }

    #[test]
    fn all_data_lists_every_active_row_and_the_taken_goals() {
        let mut harness = Harness::new();
        harness.set_entry(ONE_ORE, Status::RewardTaken);
        harness.set_entry(DISUSED, Status::Finished);
        harness
            .world
            .entity_mut(harness.player)
            .get_mut::<Achievements>()
            .unwrap()
            .taken_goals
            .insert(GOAL);

        harness.run(notify_all);

        let all: Vec<AchievementAllDataNotify> = harness.sent_of();
        assert_eq!(all.len(), 1);
        let ids: Vec<u32> = all[0].achievement_list.iter().map(|item| item.id).collect();
        assert_eq!(ids, [81_001, 81_002, 81_003, 81_004, 81_005, 81_006]);
        let taken = &all[0].achievement_list[1];
        assert_eq!(taken.status, ProtoStatus::REWARD_TAKEN);
        assert_eq!((taken.cur_progress, taken.total_progress), (1, 1));
        assert_eq!(taken.finish_timestamp, 1);
        assert_eq!(all[0].achievement_list[0].status, ProtoStatus::UNFINISHED);
        assert_eq!(all[0].reward_taken_goal_id_list, [GOAL.0]);
    }
}
