//! World watchers: 7.2's `WorldWatcherConfigData`, owned here as the global rows are.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::ActionReason;
use open_shen_proto::Command;
use open_shen_proto::game::{
    ActionReasonType, Retcode, TakeWorldWatcherRewardBatchReq, TakeWorldWatcherRewardBatchRsp,
    TakeWorldWatcherRewardReq, TakeWorldWatcherRewardRsp, UpdateWorldWatcherNotify,
    WorldWatcherAllDataNotify, WorldWatcherInfo, WorldWatcherInfoUpdateNotify,
};
use open_shen_types::{ItemLimitType, RewardId};
use tracing::debug;

use crate::api::{add_all, is_announced, pay_rewards, progress};
use crate::event::WatcherProgressed;
use crate::state::{WatcherConfig, WatcherId, WatcherKind, WatcherStatus, Watchers};

/// The world watcher limit types have no 7.2 code (079 "Item output limits").
const REASON: ActionReason =
    ActionReason::limited(ActionReasonType::WORLD_WATCHER, ItemLimitType::NONE);

/// Every row not disused; a finished one stays live, as its reward is taken later.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let watchers = data
        .watcher()
        .worlds
        .iter()
        .filter(|row| !row.is_disuse)
        .map(|row| {
            let id = WatcherId::new(WatcherKind::World, row.id);
            (id, WatcherConfig::new(&row.trigger_config, row.progress))
        });

    add_all(world, player, watchers);
}

/// The burst's list: every row not disused, in id order.
pub(crate) fn all_data(world: &World, player: Entity) -> WorldWatcherAllDataNotify {
    let data = world.resource::<GameData>().0.clone();
    let watcher_info_list = data
        .watcher()
        .worlds
        .iter()
        .filter(|row| !row.is_disuse)
        .map(|row| info(world, player, row.id))
        .collect();

    WorldWatcherAllDataNotify {
        watcher_info_list,
        ..Default::default()
    }
}

/// `UpdateWorldWatcherNotify` for a `World` watcher's change once the burst ran.
pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::World {
        return;
    }
    let Some(player) = world
        .get_resource::<PlayerIndex>()
        .and_then(|index| index.get(event.uid))
    else {
        return;
    };
    if !is_announced(world, player) {
        return;
    }

    let notify = UpdateWorldWatcherNotify {
        watcher_info: Some(info(world, player, event.watcher_id.id)),
        ..Default::default()
    };
    send(world, Recipient::Player(event.uid), notify);
}

/// The client's take sender; its response only surfaces a non-zero retcode's text.
pub(crate) fn on_take(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeWorldWatcherRewardReq,
) -> TakeWorldWatcherRewardRsp {
    let taken = take(world, ctx.player, req.watcher_id);
    if taken.is_ok() {
        let notify = UpdateWorldWatcherNotify {
            watcher_info: Some(info(world, ctx.player, req.watcher_id)),
            ..Default::default()
        };
        notify_taken(world, ctx.player, notify);
    }

    TakeWorldWatcherRewardRsp {
        watcher_id: req.watcher_id,
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

/// Official `onActivityTakeWatcherRewardBatchReq`: a row that fails is skipped, not the batch.
pub(crate) fn on_take_batch(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeWorldWatcherRewardBatchReq,
) -> TakeWorldWatcherRewardBatchRsp {
    if req.watcher_id_list.is_empty() {
        return TakeWorldWatcherRewardBatchRsp {
            retcode: Retcode::FAIL.0,
            ..Default::default()
        };
    }

    let mut watcher_id_list = Vec::new();
    for &id in &req.watcher_id_list {
        match take(world, ctx.player, id) {
            Ok(()) => watcher_id_list.push(id),
            Err(retcode) => debug!("world watcher {id} not taken in a batch: {retcode:?}"),
        }
    }

    if !watcher_id_list.is_empty() {
        let notify = WorldWatcherInfoUpdateNotify {
            watcher_info_list: watcher_id_list
                .iter()
                .map(|&id| info(world, ctx.player, id))
                .collect(),
            ..Default::default()
        };
        notify_taken(world, ctx.player, notify);
    }

    TakeWorldWatcherRewardBatchRsp {
        watcher_id_list,
        retcode: Retcode::SUCC.0,
        ..Default::default()
    }
}

/// The row is marked taken before its reward is granted, as official `takeWatcherReward`.
fn take(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.watcher().worlds.get(id).filter(|row| !row.is_disuse) else {
        return Err(Retcode::FAIL);
    };

    let watcher = WatcherId::new(WatcherKind::World, id);
    let finished = progress(world, player, watcher)
        .is_some_and(|progress| progress.status == WatcherStatus::Finished);
    if !finished {
        return Err(Retcode::WORLD_WATCHER_REWARD_NOT_FINISHED);
    }
    if is_taken(world, player, id) {
        return Err(Retcode::WORLD_WATCHER_REWARD_TAKEN);
    }

    let rewards = (row.reward_id != 0)
        .then_some(RewardId(row.reward_id))
        .into_iter()
        .collect();
    pay_rewards(world, player, rewards, REASON, |world| {
        let mut entity = world.entity_mut(player);
        let mut watchers = entity.entry::<Watchers>().or_default().into_mut();
        watchers.taken_world.insert(id);
    })
}

/// A watcher no longer live reads as 0 of its row's progress, as the client's table does.
fn info(world: &World, player: Entity, id: u32) -> WorldWatcherInfo {
    let watcher = WatcherId::new(WatcherKind::World, id);
    let (cur_progress, total_progress) = match progress(world, player, watcher) {
        Some(progress) => (progress.cur, progress.total),
        None => (0, row_progress(world, id)),
    };

    WorldWatcherInfo {
        watcher_id: id,
        cur_progress,
        total_progress,
        is_taken_reward: is_taken(world, player, id),
        ..Default::default()
    }
}

fn row_progress(world: &World, id: u32) -> u32 {
    let data = &world.resource::<GameData>().0;
    data.watcher().worlds.get(id).map_or(0, |row| row.progress)
}

fn is_taken(world: &World, player: Entity, id: u32) -> bool {
    world
        .get::<Watchers>(player)
        .is_some_and(|watchers| watchers.taken_world.contains(&id))
}

fn notify_taken<M: Command>(world: &mut World, player: Entity, notify: M) {
    if !is_announced(world, player) {
        return;
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item;
    use open_shen_proto::game::{
        Retcode, TakeWorldWatcherRewardBatchReq, TakeWorldWatcherRewardBatchRsp,
        TakeWorldWatcherRewardReq, TakeWorldWatcherRewardRsp, UpdateWorldWatcherNotify,
        WorldWatcherAllDataNotify, WorldWatcherInfo, WorldWatcherInfoUpdateNotify,
    };
    use open_shen_resources::{TriggerConfig, TypeName, WatcherTriggerType, WorldWatcherRow};
    use open_shen_types::QuestId;

    use super::{on_take, on_take_batch};
    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind, WatcherStatus};
    use crate::testing::{Harness, OTHER_ITEM, REWARD, of};

    const OFFERING: WatcherId = WatcherId::new(WatcherKind::World, 100_001_001);
    const LEGEND: WatcherId = WatcherId::new(WatcherKind::World, 100_101_011);
    const DISUSED: WatcherId = WatcherId::new(WatcherKind::World, 100_302_003);

    fn row(id: WatcherId, quests: &str, is_disuse: bool) -> WorldWatcherRow {
        WorldWatcherRow {
            id: id.id,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::FinishQuestAnd),
                params: [quests, "", "", "", ""].map(Box::from),
            },
            progress: 1,
            reward_id: REWARD.0,
            is_disuse,
            ..WorldWatcherRow::default()
        }
    }

    fn harness() -> Harness {
        Harness::with_world_watchers(vec![
            row(OFFERING, "11,12", false),
            row(LEGEND, "13", false),
            row(DISUSED, "11", true),
        ])
    }

    fn finish(harness: &mut Harness, quest: u32) {
        harness.finish_quest(QuestId(quest));
        harness.feed(WatcherEvent::QuestFinished {
            quest_id: QuestId(quest),
        });
    }

    /// Both rows finished, the burst run and its packets dropped.
    fn finished() -> Harness {
        let mut harness = harness();
        harness.login();
        for quest in [11, 12, 13] {
            finish(&mut harness, quest);
        }
        harness.sent();
        harness
    }

    fn take(harness: &mut Harness, watcher_id: u32) -> TakeWorldWatcherRewardRsp {
        let req = TakeWorldWatcherRewardReq {
            watcher_id,
            ..Default::default()
        };
        let ctx = harness.ctx();
        let rsp = on_take(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn take_batch(
        harness: &mut Harness,
        watcher_id_list: Vec<u32>,
    ) -> TakeWorldWatcherRewardBatchRsp {
        let req = TakeWorldWatcherRewardBatchReq {
            watcher_id_list,
            ..Default::default()
        };
        let ctx = harness.ctx();
        let rsp = on_take_batch(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn held(harness: &Harness) -> u32 {
        item::count(&harness.world, harness.player, OTHER_ITEM)
    }

    fn info(id: WatcherId, cur_progress: u32, is_taken_reward: bool) -> WorldWatcherInfo {
        WorldWatcherInfo {
            watcher_id: id.id,
            cur_progress,
            total_progress: 1,
            is_taken_reward,
            ..Default::default()
        }
    }

    fn is_taken(harness: &Harness, id: WatcherId) -> bool {
        let watchers = harness.world.get::<crate::state::Watchers>(harness.player);
        watchers.is_some_and(|watchers| watchers.taken_world.contains(&id.id))
    }

    #[test]
    fn every_world_watcher_row_not_disused_is_live_from_spawn() {
        let harness = harness();

        assert_eq!(harness.progress(OFFERING).unwrap().cur, 0);
        assert!(harness.progress(DISUSED).is_none());
    }

    #[test]
    fn a_finish_quest_and_world_watcher_steps_once_its_quests_finish_and_stays_live() {
        let mut harness = harness();

        finish(&mut harness, 11);
        assert_eq!(harness.progress(OFFERING).unwrap().cur, 0);
        finish(&mut harness, 12);

        let progress = harness.progress(OFFERING).unwrap();
        assert_eq!(
            (progress.cur, progress.status),
            (1, WatcherStatus::Finished)
        );
    }

    #[test]
    fn the_burst_lists_every_world_watcher_not_disused_with_its_progress() {
        let mut harness = harness();
        finish(&mut harness, 13);

        harness.login();

        let lists: Vec<WorldWatcherAllDataNotify> = of(&harness.sent());
        assert_eq!(lists.len(), 1);
        let expected = [info(OFFERING, 0, false), info(LEGEND, 1, false)];
        assert_eq!(lists[0].watcher_info_list, expected);
    }

    #[test]
    fn a_world_watcher_s_progress_is_notified_once_the_burst_ran() {
        let mut harness = harness();
        finish(&mut harness, 13);
        assert!(of::<UpdateWorldWatcherNotify>(&harness.sent()).is_empty());
        harness.login();
        harness.sent();

        finish(&mut harness, 11);
        finish(&mut harness, 12);

        let updates: Vec<UpdateWorldWatcherNotify> = of(&harness.sent());
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].watcher_info, Some(info(OFFERING, 1, false)));
    }

    #[test]
    fn taking_a_finished_world_watcher_grants_its_reward_once_and_marks_it_taken() {
        let mut harness = finished();

        let rsp = take(&mut harness, OFFERING.id);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.watcher_id, OFFERING.id);
        assert_eq!(held(&harness), 1);
        assert!(is_taken(&harness, OFFERING));
        let updates: Vec<UpdateWorldWatcherNotify> = of(&harness.sent());
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].watcher_info, Some(info(OFFERING, 1, true)));

        let again = take(&mut harness, OFFERING.id);

        assert_eq!(again.retcode, Retcode::WORLD_WATCHER_REWARD_TAKEN.0);
        assert_eq!(again.watcher_id, OFFERING.id);
        assert_eq!(held(&harness), 1);
        assert!(of::<UpdateWorldWatcherNotify>(&harness.sent()).is_empty());
    }

    #[test]
    fn an_unfinished_unknown_or_disused_world_watcher_is_refused() {
        let mut harness = harness();
        harness.login();
        harness.sent();

        let unfinished = take(&mut harness, OFFERING.id);
        let unknown = take(&mut harness, 999_999);
        let disused = take(&mut harness, DISUSED.id);

        assert_eq!(
            unfinished.retcode,
            Retcode::WORLD_WATCHER_REWARD_NOT_FINISHED.0
        );
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
        assert_eq!(disused.retcode, Retcode::FAIL.0);
        assert_eq!(held(&harness), 0);
        assert!(!is_taken(&harness, OFFERING));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn the_batch_takes_each_world_watcher_it_can_and_lists_only_those() {
        let mut harness = harness();
        harness.login();
        finish(&mut harness, 13);
        harness.sent();

        let partly = take_batch(&mut harness, vec![LEGEND.id, OFFERING.id, LEGEND.id]);

        assert_eq!(partly.retcode, Retcode::SUCC.0);
        assert_eq!(partly.watcher_id_list, [LEGEND.id]);
        assert!(is_taken(&harness, LEGEND));
        assert!(!is_taken(&harness, OFFERING));
        assert_eq!(held(&harness), 1);
        let updates: Vec<WorldWatcherInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].watcher_info_list, [info(LEGEND, 1, true)]);

        finish(&mut harness, 11);
        finish(&mut harness, 12);
        harness.sent();
        let rest = take_batch(&mut harness, vec![LEGEND.id, OFFERING.id]);

        assert_eq!(rest.retcode, Retcode::SUCC.0);
        assert_eq!(rest.watcher_id_list, [OFFERING.id]);
        assert_eq!(held(&harness), 2);
        let updates: Vec<WorldWatcherInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].watcher_info_list, [info(OFFERING, 1, true)]);
    }

    #[test]
    fn a_batch_taking_nothing_succeeds_with_an_empty_list_and_no_notify() {
        let mut harness = harness();
        harness.login();
        harness.sent();

        let rsp = take_batch(&mut harness, vec![OFFERING.id, 999_999]);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.watcher_id_list.is_empty());
        assert_eq!(held(&harness), 0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn an_empty_batch_fails() {
        let mut harness = finished();

        let rsp = take_batch(&mut harness, Vec::new());

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(rsp.watcher_id_list.is_empty());
        assert!(harness.sent().is_empty());
    }
}
