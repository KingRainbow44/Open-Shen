//! Official `addWatcher`, `onWatcherProgressUpdate`, `finishAchievement` and the notifies.

use std::collections::HashMap;

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{
    self as watcher, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed,
};
use open_shen_proto::game::achievement::Status as ProtoStatus;
use open_shen_proto::game::{Achievement, AchievementAllDataNotify, AchievementUpdateNotify};
use open_shen_resources::{AchievementRow, Table};
use open_shen_types::Uid;
use tracing::{debug, warn};

use super::state::{AchievementId, Achievements, Entry, Status};
use crate::send_to;

pub(crate) const fn watcher_id(id: AchievementId) -> WatcherId {
    WatcherId::new(WatcherKind::Achievement, id.0)
}

/// Official `achievement_to_watcher_map_`: a stage on its root's trigger shares the root's watcher.
#[derive(Resource, Debug, Default)]
pub(crate) struct StageWatchers {
    watcher_of: HashMap<AchievementId, AchievementId>,
    /// Ascending; a root with no matching stage lists itself alone.
    by_watcher: HashMap<AchievementId, Vec<AchievementId>>,
}

impl StageWatchers {
    /// A stage whose trigger differs from its root's gets its own, also where official refuses it.
    pub(crate) fn build(rows: &Table<AchievementRow>) -> Self {
        let mut stages = Self::default();
        for row in rows.iter() {
            let id = AchievementId(row.id);
            let watcher = match chain_root(rows, row) {
                Some(root) if root.trigger_config == row.trigger_config => AchievementId(root.id),
                Some(_) => id,
                None => {
                    warn!("achievement {id:?} has a broken stage chain; it keeps its own watcher");
                    id
                }
            };
            stages.watcher_of.insert(id, watcher);
            stages.by_watcher.entry(watcher).or_default().push(id);
        }
        for ids in stages.by_watcher.values_mut() {
            ids.sort_unstable();
        }

        stages
    }

    pub(crate) fn watcher(&self, id: AchievementId) -> AchievementId {
        self.watcher_of.get(&id).copied().unwrap_or(id)
    }

    pub(crate) fn sharing(&self, watcher: AchievementId) -> &[AchievementId] {
        self.by_watcher.get(&watcher).map_or(&[], Vec::as_slice)
    }
}

/// The first stage up `preStageAchievementId`; `None` on a missing stage or a loop.
fn chain_root<'a>(
    rows: &'a Table<AchievementRow>,
    row: &'a AchievementRow,
) -> Option<&'a AchievementRow> {
    let mut stage = row;
    for _ in 0..rows.len() {
        if stage.pre_stage_achievement_id == 0 {
            return Some(stage);
        }
        stage = rows.get(stage.pre_stage_achievement_id)?;
    }

    None
}

pub(crate) fn init(world: &mut World, init: &WorldInit) {
    world.insert_resource(StageWatchers::build(&init.data.achievement().achievements));
}

/// The watcher an achievement progresses on, its chain root's when they share one.
fn shared_watcher(world: &World, id: AchievementId) -> WatcherId {
    watcher_id(world.resource::<StageWatchers>().watcher(id))
}

/// The root's config on a shared watcher; `add` is idempotent, so each stage may add it.
fn watcher_config(rows: &Table<AchievementRow>, watcher: AchievementId) -> Option<WatcherConfig> {
    let row = rows.get(watcher.0)?;
    Some(WatcherConfig::new(&row.trigger_config, row.progress))
}

/// Every unfinished, non-disused row gets its watcher; a move reloads them all dormant.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let state = world
        .get::<Achievements>(player)
        .cloned()
        .unwrap_or_default();
    let rows = &data.achievement().achievements;
    let stages = world.resource::<StageWatchers>();
    let mut watchers = Vec::new();
    for row in rows.iter() {
        let id = AchievementId(row.id);
        if row.is_disuse || state.entries.contains_key(&id) {
            continue;
        }
        let watcher = stages.watcher(id);
        if let Some(config) = watcher_config(rows, watcher) {
            watchers.push((watcher_id(watcher), config));
        }
    }

    watcher::add_all(world, player, watchers);
}

/// Finishes each open stage at its target, then sends those; a finished root's re-add sends none.
pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::Achievement {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let watcher = AchievementId(event.watcher_id.id);
    let stages = world.resource::<StageWatchers>().sharing(watcher).to_vec();
    if stages.is_empty() {
        debug!("progress of achievement {watcher:?}, which this pack lacks, ignored");
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let mut updated = Vec::new();
    for id in stages {
        let Some(row) = data.achievement().achievements.get(id.0) else {
            continue;
        };
        let finished = world
            .get::<Achievements>(player)
            .is_some_and(|state| state.entries.contains_key(&id));
        if finished || row.is_disuse {
            continue;
        }

        if event.cur >= row.progress {
            finish(world, player, row);
        }
        updated.push(id);
    }
    send_update(world, player, &updated);
}

/// An achievement finished or had its reward taken; the seam hands it to the quests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AchievementMoved {
    pub uid: Uid,
    pub id: AchievementId,
    pub status: Status,
}

impl Event for AchievementMoved {}

pub(crate) fn report_moved(world: &mut World, player: Entity, id: AchievementId, status: Status) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        emit(world, AchievementMoved { uid, id, status });
    }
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

    report_moved(world, player, AchievementId(row.id), Status::Finished);

    if row.is_delete_watcher_after_finish {
        let watcher = shared_watcher(world, AchievementId(row.id));
        watcher::remove(world, player, watcher);
    }
}

/// The wire `Achievement.Status` code, unfinished with no entry; `None` for a row the pack lacks.
pub fn status_code(world: &World, player: Entity, id: AchievementId) -> Option<u32> {
    let data = &world.resource::<GameData>().0;
    data.achievement().achievements.get(id.0)?;
    let entry = world
        .get::<Achievements>(player)
        .and_then(|state| state.entries.get(&id));
    let unfinished = ProtoStatus::UNFINISHED.0 as u32;

    Some(entry.map_or(unfinished, |entry| entry.status.code()))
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
            let watcher = shared_watcher(world, AchievementId(row.id));
            let watcher = watcher::progress(world, player, watcher);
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
    use open_shen_resources::Table;

    use crate::testing::{
        CAPPED_A, COLLECT, DISUSED, GOAL, Harness, NOW, ONE_ORE, STAGE_ONE, STAGE_ORE, STAGE_TWO,
        STUCK, ZERO, achievement_tables,
    };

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
    fn the_status_code_reads_unfinished_finished_and_taken_and_none_off_the_pack() {
        let mut harness = Harness::new();
        let code = |harness: &Harness, id| status_code(&harness.world, harness.player, id);

        let unfinished = code(&harness, COLLECT);
        harness.set_entry(COLLECT, Status::RewardTaken);

        assert_eq!(unfinished, Some(ProtoStatus::UNFINISHED.0 as u32));
        assert_eq!(code(&harness, ZERO), Some(Status::Finished.code()));
        assert_eq!(code(&harness, COLLECT), Some(Status::RewardTaken.code()));
        assert_eq!(code(&harness, AchievementId(1)), None);
    }

    #[test]
    fn an_achievement_with_no_progress_finishes_at_spawn() {
        let harness = Harness::new();

        assert_eq!(status(&harness, ZERO), Some(Status::Finished));
    }

    #[test]
    fn a_stage_shares_its_chain_root_s_watcher_only_when_the_triggers_match() {
        let tables = achievement_tables();
        let collect = tables.achievements.get(COLLECT.0).unwrap();
        let mut rows: Vec<AchievementRow> = tables.achievements.iter().cloned().collect();
        rows.push(AchievementRow {
            id: 81_009,
            pre_stage_achievement_id: STAGE_TWO.0,
            ..collect.clone()
        });
        rows.push(AchievementRow {
            id: 81_010,
            pre_stage_achievement_id: 99_999,
            ..collect.clone()
        });

        let stages = StageWatchers::build(&Table::from_rows("achievements", rows).unwrap());

        assert_eq!(stages.watcher(STAGE_TWO), STAGE_ONE);
        assert_eq!(stages.watcher(STAGE_ONE), STAGE_ONE);
        assert_eq!(stages.watcher(AchievementId(81_009)), AchievementId(81_009));
        assert_eq!(stages.watcher(AchievementId(81_010)), AchievementId(81_010));
        assert_eq!(stages.sharing(STAGE_ONE), [STAGE_ONE, STAGE_TWO]);
        assert!(stages.sharing(STAGE_TWO).is_empty());
    }

    #[test]
    fn a_stage_chain_progresses_on_its_root_s_watcher_and_finishes_stage_by_stage() {
        let mut harness = Harness::new();
        assert_eq!(harness.progress(STAGE_ONE).unwrap().total, 1);
        assert!(harness.progress(STAGE_TWO).is_none());

        harness.grant(STAGE_ORE, 1);
        let first: Vec<AchievementUpdateNotify> = harness.sent_of();
        harness.grant(STAGE_ORE, 2);

        let lines: Vec<(u32, ProtoStatus, u32)> = first
            .iter()
            .flat_map(|notify| &notify.achievement_list)
            .map(|item| (item.id, item.status, item.cur_progress))
            .collect();
        assert_eq!(
            lines,
            [
                (STAGE_ONE.0, ProtoStatus::FINISHED, 1),
                (STAGE_TWO.0, ProtoStatus::UNFINISHED, 1)
            ]
        );
        assert_eq!(status(&harness, STAGE_ONE), Some(Status::Finished));
        assert_eq!(status(&harness, STAGE_TWO), Some(Status::Finished));
    }

    #[test]
    fn a_restore_re_adding_a_finished_root_s_watcher_reports_only_open_stages() {
        let mut first = Harness::new();
        first.grant(STAGE_ORE, 1);
        let save = first.save();

        let mut harness = Harness::restored(&save);

        let updates: Vec<AchievementUpdateNotify> = harness.sent_of();
        let lines: Vec<(u32, ProtoStatus, u32)> = updates
            .iter()
            .flat_map(|notify| &notify.achievement_list)
            .map(|item| (item.id, item.status, item.cur_progress))
            .collect();
        assert_eq!(lines, [(STAGE_TWO.0, ProtoStatus::UNFINISHED, 1)]);
        assert_eq!(harness.progress(STAGE_ONE).unwrap().cur, 1);
        assert_eq!(status(&harness, STAGE_TWO), None);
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
        assert_eq!(
            ids,
            [
                81_001, 81_002, 81_003, 81_004, 81_005, 81_006, 81_007, 81_008, 81_011
            ]
        );
        let taken = &all[0].achievement_list[1];
        assert_eq!(taken.status, ProtoStatus::REWARD_TAKEN);
        assert_eq!((taken.cur_progress, taken.total_progress), (1, 1));
        assert_eq!(taken.finish_timestamp, 1);
        assert_eq!(all[0].achievement_list[0].status, ProtoStatus::UNFINISHED);
        assert_eq!(all[0].reward_taken_goal_id_list, [GOAL.0]);
    }
}
