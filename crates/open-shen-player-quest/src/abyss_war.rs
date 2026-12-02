//! The 7.2 Abyss war map: its level and region requests and the states it reads.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::AbyssWarLevelRow;
use open_shen_types::{Retcode, Uid};
use tracing::debug;

use crate::exec_state::{ABYSS_WAR_STARTED, AbyssWar, AbyssWarMap, ExecState, set_abyss_war_state};
use crate::notify::{audience, uid};
use crate::tables;

/// The 7.2 map asks only for a level not running; agent: any listed level runs, finished or not.
pub(crate) fn on_start_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestAbyssWarStartLevelReq,
) {
    let level = req.level_id;
    if tables(world).quest().abyss_war_levels.get(level).is_none() {
        debug!("Abyss war level {level} has no row, not started");
        return;
    }

    set_abyss_war_state(
        world,
        ctx.player,
        AbyssWarMap::Level,
        &[level],
        ABYSS_WAR_STARTED,
    );
}

/// What the 7.2 in-level watcher sends once the avatar has stayed outside every region for 5 s.
const NO_LIMIT_REGION: u32 = 0;

/// The 7.2 map sends a running level's region; agent: any region a level row names starts.
pub(crate) fn on_set_limit_region(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestAbyssWarSetLimitRegionReq,
) {
    let region = req.limit_region_id;
    if region == NO_LIMIT_REGION {
        return;
    }

    let tables = tables(world);
    let named = |level: &AbyssWarLevelRow| level.limit_region_id == region;
    if !tables.quest().abyss_war_levels.iter().any(named) {
        debug!("Abyss war limit region {region} is no level's, not started");
        return;
    }

    let held = world.get::<ExecState>(ctx.player);
    let started = held.and_then(|state| state.abyss_war.regions.get(&region));
    if started == Some(&ABYSS_WAR_STARTED) {
        return;
    }

    set_abyss_war_state(
        world,
        ctx.player,
        AbyssWarMap::LimitRegion,
        &[region],
        ABYSS_WAR_STARTED,
    );
}

fn level_info((&level_id, &state): (&u32, &u32)) -> wire::QuestAbyssWarLevelInfo {
    wire::QuestAbyssWarLevelInfo {
        level_id,
        state: wire::QuestAbyssWarLevelStatus(state.cast_signed()),
        ..Default::default()
    }
}

fn region_info((&limit_region_id, &state): (&u32, &u32)) -> wire::QuestAbyssWarLimitRegionInfo {
    wire::QuestAbyssWarLimitRegionInfo {
        limit_region_id,
        state: wire::QuestAbyssWarLimitRegionStatus(state.cast_signed()),
        ..Default::default()
    }
}

/// Its own start and no stages: no earlier value is held and nothing builds a stage.
fn account_info((&r#type, &value): (&u32, &i64)) -> wire::QuestAbyssWarAccountInfo {
    let value = i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX });

    wire::QuestAbyssWarAccountInfo {
        r#type,
        value,
        start_value: value,
        ..Default::default()
    }
}

fn account_infos(abyss_war: &AbyssWar) -> Vec<wire::QuestAbyssWarAccountInfo> {
    abyss_war.account.iter().map(account_info).collect()
}

/// What the 7.2 battle report page asks for as it opens.
pub(crate) fn on_account(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::QuestAbyssWarAccountReq,
) -> wire::QuestAbyssWarAccountRsp {
    let held = world.get::<ExecState>(ctx.player);
    let account_info_list = held.map_or_else(Vec::new, |state| account_infos(&state.abyss_war));

    wire::QuestAbyssWarAccountRsp {
        retcode: Retcode::SUCC.0,
        account_info_list,
        ..Default::default()
    }
}

/// Every list whole, since the 7.2 quest module replaces its copy with each notify.
fn data_notify(abyss_war: &AbyssWar) -> wire::QuestAbyssWarDataNotify {
    wire::QuestAbyssWarDataNotify {
        level_info_list: abyss_war.levels.iter().map(level_info).collect(),
        limit_region_info_list: abyss_war.regions.iter().map(region_info).collect(),
        account_info_list: account_infos(abyss_war),
        ..Default::default()
    }
}

fn send_states(world: &mut World, player: Entity, to: Uid) {
    let notify = world
        .get::<ExecState>(player)
        .map_or_else(Default::default, |state| data_notify(&state.abyss_war));
    send(world, Recipient::Player(to), notify);
}

/// The login burst's copy, sent even when nothing is set.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    if let Some(to) = uid(world, player) {
        send_states(world, player, to);
    }
}

/// After any Abyss war write or exec; the login burst carries a write made during its refresh.
pub(crate) fn notify_changed(world: &mut World, player: Entity) {
    if let Some(to) = audience(world, player) {
        send_states(world, player, to);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::api;
    use crate::exec_state::exec_state;
    use crate::gate::Gate;
    use crate::notify::Refreshing;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        ABYSS_LEVEL, ABYSS_LEVEL_QUEST, ABYSS_REGION, ABYSS_REGION_QUEST, Harness, of,
    };

    const FINISHED: u32 = 4;

    fn start(harness: &mut Harness, level_id: u32) {
        let ctx = harness.ctx();
        let req = wire::QuestAbyssWarStartLevelReq {
            level_id,
            ..Default::default()
        };
        on_start_level(&mut harness.world, &ctx, req);
        harness.settle();
    }

    fn set_region(harness: &mut Harness, limit_region_id: u32) {
        let ctx = harness.ctx();
        let req = wire::QuestAbyssWarSetLimitRegionReq {
            limit_region_id,
            ..Default::default()
        };
        on_set_limit_region(&mut harness.world, &ctx, req);
        harness.settle();
    }

    fn regions(harness: &Harness) -> BTreeMap<u32, u32> {
        harness
            .world
            .get::<ExecState>(harness.player)
            .map(|state| state.abyss_war.regions.clone())
            .unwrap_or_default()
    }

    fn levels(harness: &Harness) -> BTreeMap<u32, u32> {
        harness
            .world
            .get::<ExecState>(harness.player)
            .map(|state| state.abyss_war.levels.clone())
            .unwrap_or_default()
    }

    fn level(level_id: u32, state: wire::QuestAbyssWarLevelStatus) -> wire::QuestAbyssWarLevelInfo {
        wire::QuestAbyssWarLevelInfo {
            level_id,
            state,
            ..Default::default()
        }
    }

    #[test]
    fn a_listed_level_the_map_asks_for_runs_and_finishes_the_step_waiting_on_it() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: ABYSS_LEVEL_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        harness.sent();

        start(&mut harness, ABYSS_LEVEL);

        let state = api::state(&harness.world, harness.player, ABYSS_LEVEL_QUEST);
        assert_eq!(state, QuestState::Finished);
        assert_eq!(levels(&harness), BTreeMap::from([(ABYSS_LEVEL, 3)]));
        let sent: Vec<wire::QuestAbyssWarDataNotify> = of(&harness.sent());
        let running = wire::QuestAbyssWarLevelStatus::RUNNING;
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].level_info_list, [level(ABYSS_LEVEL, running)]);
    }

    #[test]
    fn a_finished_level_runs_again_and_one_with_no_row_never_does() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        set_abyss_war_state(world, player, AbyssWarMap::Level, &[ABYSS_LEVEL], FINISHED);
        harness.settle();
        harness.sent();

        start(&mut harness, 999);
        let unlisted = harness.sent();
        start(&mut harness, ABYSS_LEVEL);

        assert!(unlisted.is_empty());
        assert_eq!(levels(&harness), BTreeMap::from([(ABYSS_LEVEL, 3)]));
    }

    #[test]
    fn a_running_level_s_region_the_map_sends_starts_and_finishes_the_step_waiting_on_it() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: ABYSS_REGION_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        harness.sent();

        set_region(&mut harness, ABYSS_REGION);

        let state = api::state(&harness.world, harness.player, ABYSS_REGION_QUEST);
        assert_eq!(state, QuestState::Finished);
        assert_eq!(regions(&harness), BTreeMap::from([(ABYSS_REGION, 3)]));
        let sent: Vec<wire::QuestAbyssWarDataNotify> = of(&harness.sent());
        let start = wire::QuestAbyssWarLimitRegionStatus::START;
        let region = wire::QuestAbyssWarLimitRegionInfo {
            limit_region_id: ABYSS_REGION,
            state: start,
            ..Default::default()
        };
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].limit_region_info_list, [region]);
    }

    #[test]
    fn a_region_already_started_is_not_written_or_sent_again() {
        let mut harness = Harness::new();
        set_region(&mut harness, ABYSS_REGION);
        harness.sent();

        set_region(&mut harness, ABYSS_REGION);

        assert!(harness.sent().is_empty());
        assert_eq!(regions(&harness), BTreeMap::from([(ABYSS_REGION, 3)]));
    }

    #[test]
    fn the_watcher_s_zero_and_a_region_no_level_names_start_nothing() {
        let mut harness = Harness::new();

        set_region(&mut harness, 0);
        set_region(&mut harness, 999);

        assert!(regions(&harness).is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn the_notify_lists_every_level_and_region_with_its_state_in_id_order() {
        let abyss_war = AbyssWar {
            levels: BTreeMap::from([(10, 3), (1, 4)]),
            regions: BTreeMap::from([(20238002, 2)]),
            account: BTreeMap::from([(1001, 18)]),
        };

        let notify = data_notify(&abyss_war);

        let finish = wire::QuestAbyssWarLevelStatus::FINISH;
        let running = wire::QuestAbyssWarLevelStatus::RUNNING;
        assert_eq!(
            notify.level_info_list,
            [level(1, finish), level(10, running)]
        );
        let to_be_started = wire::QuestAbyssWarLimitRegionStatus::TO_BE_STARTED;
        let region = wire::QuestAbyssWarLimitRegionInfo {
            limit_region_id: 20238002,
            state: to_be_started,
            ..Default::default()
        };
        assert_eq!(notify.limit_region_info_list, [region]);
    }

    fn account(r#type: u32, value: i32) -> wire::QuestAbyssWarAccountInfo {
        wire::QuestAbyssWarAccountInfo {
            r#type,
            value,
            start_value: value,
            ..Default::default()
        }
    }

    #[test]
    fn the_notify_lists_each_account_value_as_its_own_start() {
        let abyss_war = AbyssWar {
            account: BTreeMap::from([(1002, 150), (1001, -7), (1003, i64::from(i32::MAX) + 1)]),
            ..Default::default()
        };

        let notify = data_notify(&abyss_war);

        let accounts = [
            account(1001, -7),
            account(1002, 150),
            account(1003, i32::MAX),
        ];
        assert_eq!(notify.account_info_list, accounts);
    }

    #[test]
    fn the_account_request_answers_every_account_value() {
        let mut harness = Harness::new();
        let mut held = exec_state(&mut harness.world, harness.player);
        held.abyss_war.account = BTreeMap::from([(1004, 3), (1002, 120)]);
        let ctx = harness.ctx();

        let rsp = on_account(&mut harness.world, &ctx, Default::default());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let accounts = [account(1002, 120), account(1004, 3)];
        assert_eq!(rsp.account_info_list, accounts);
    }

    #[test]
    fn the_quest_login_burst_sends_the_states_and_a_write_during_its_refresh_sends_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;
        crate::notify::notify_all(&mut harness.world, player);
        let empty: Vec<wire::QuestAbyssWarDataNotify> = of(&harness.sent());

        harness.world.entity_mut(player).insert(Refreshing);
        let world = &mut harness.world;
        set_abyss_war_state(
            world,
            player,
            AbyssWarMap::LimitRegion,
            &[20238015],
            ABYSS_WAR_STARTED,
        );
        harness.settle();
        harness.world.entity_mut(player).remove::<Refreshing>();
        let refreshing = harness.sent();
        crate::notify::notify_all(&mut harness.world, player);
        let list: Vec<wire::QuestAbyssWarDataNotify> = of(&harness.sent());

        assert_eq!(empty, [wire::QuestAbyssWarDataNotify::default()]);
        assert!(of::<wire::QuestAbyssWarDataNotify>(&refreshing).is_empty());
        assert_eq!(list.len(), 1);
        let regions = &list[0].limit_region_info_list;
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].limit_region_id, 20238015);
    }
}
