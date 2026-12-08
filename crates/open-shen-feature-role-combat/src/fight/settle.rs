use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    RoleCombatActResult, RoleCombatCoinChangeReason, RoleCombatLevelTarget, RoleCombatSettleInfo,
};
use tracing::{debug, warn};

use crate::fight::target::{settled_targets, withheld_coin};
use crate::fight::{act_coin, act_row};
use crate::handlers::{change_coin, notify_data, notify_detail};
use crate::run::RoleCombat;

/// How an act's dungeon ended, as the game's seam reads it from the dungeon settle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActOutcome {
    Success,
    Fail,
    /// A stage quit or a scene teardown.
    Cancel,
}

/// Ends the act under way.
///
/// A won one pays its coin once, moves on and builds 677's info.
pub fn on_act_settled(
    world: &mut World,
    player: Entity,
    outcome: ActOutcome,
    use_time: u32,
) -> Option<RoleCombatSettleInfo> {
    let (coin, target_list) = end_act(world, player, outcome)?;
    pay(world, player, coin);
    notify_detail(world, player);

    let run = world.get::<RoleCombat>(player)?.run.as_ref()?;
    let act_result = RoleCombatActResult {
        difficulty_id: run.difficulty.0,
        ..RoleCombatActResult::default()
    };

    Some(RoleCombatSettleInfo {
        act_result: Some(act_result),
        difficulty_id: run.difficulty.0,
        coin_num: run.coin,
        use_time,
        target_list,
        ..RoleCombatSettleInfo::default()
    })
}

/// The won act's coin and targets once the run moved past it.
///
/// `None` for no win or a refused coin.
fn end_act(
    world: &mut World,
    player: Entity,
    outcome: ActOutcome,
) -> Option<(i64, Vec<RoleCombatLevelTarget>)> {
    let data = world.resource::<GameData>().0.clone();
    let acts = &data.role_combat().acts;
    let mut role_combat = world.get_mut::<RoleCombat>(player)?;
    // The fight is unsaved, so only a win that moves the run marks the save.
    let run = role_combat.bypass_change_detection().run.as_mut()?;
    let won = run.end_act(outcome)?;
    let act = act_row(acts, run, won);
    let coin = act.map_or(0, |act| act_coin(act) - withheld_coin(&run.targets, act));
    if let Err(retcode) = run.coin_after(coin) {
        warn!("act {won} stays unpaid and unfinished: its {coin} coin is refused, {retcode:?}");
        return None;
    }

    let targets = settled_targets(&run.targets, act);
    run.move_on(acts);
    role_combat.set_changed();

    Some((coin, targets))
}

/// The moved run goes out as 312, after the coin's 7853 when the act paid any.
fn pay(world: &mut World, player: Entity, coin: i64) {
    if coin == 0 {
        notify_data(world, player);
        return;
    }

    let reason = RoleCombatCoinChangeReason::LEVEL_REWARD;
    if let Err(retcode) = change_coin(world, player, coin, reason) {
        debug!("act reward of {coin} coin refused: {retcode:?}");
        notify_data(world, player);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        RoleCombatActResult, RoleCombatCoinChangeNotify, RoleCombatDataNotify,
        RoleCombatScheduleDetailNotify, RoleCombatState,
    };
    use open_shen_proto::{Command, Packet};

    use super::*;
    use crate::testing::*;

    #[test]
    fn a_settled_act_reports_the_run_s_difficulty_coin_and_targets_with_the_use_time() {
        let mut harness = in_act();
        let player = harness.player;

        let info = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95).unwrap();

        let act_result = RoleCombatActResult {
            difficulty_id: DIFFICULTY,
            ..RoleCombatActResult::default()
        };

        let target = |target_id, coin| RoleCombatLevelTarget {
            target_id,
            coin,
            ..RoleCombatLevelTarget::default()
        };

        let expected = RoleCombatSettleInfo {
            act_result: Some(act_result),
            difficulty_id: DIFFICULTY,
            coin_num: ACT_COIN,
            use_time: 95,
            target_list: vec![
                target(SWIRL_TARGET, TARGET_ROW_COIN),
                target(SWIRL_OR_OVERLOADED_TARGET, SWIRL_OR_OVERLOADED_COIN),
            ],
            ..RoleCombatSettleInfo::default()
        };

        assert_eq!(info, expected);
    }

    #[test]
    fn a_won_act_pays_its_coin_as_a_level_reward_once() {
        let mut harness = in_act();
        let player = harness.player;

        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        let again = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        assert_eq!(again, None);
        let sent = harness.sent_of::<RoleCombatCoinChangeNotify>();
        let reason = RoleCombatCoinChangeReason::LEVEL_REWARD;
        assert_eq!(
            sent.iter()
                .map(|notify| (notify.reason, notify.coin))
                .collect::<Vec<_>>(),
            [(reason, ACT_COIN)]
        );
    }

    #[test]
    fn a_won_act_s_run_goes_out_with_the_act_finished_and_the_next_one_current() {
        let mut harness = in_act();
        let player = harness.player;

        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        let sent = harness.sent_of::<RoleCombatDataNotify>();
        let data = sent.last().and_then(|notify| notify.data.clone()).unwrap();
        let finished: Vec<_> = data
            .level_list
            .iter()
            .map(|level| (level.level_id, level.is_finish))
            .collect();
        assert_eq!(finished, [(901, true), (902, false)]);
        assert_eq!(data.cur_level.map(|cur| cur.level_id), Some(902));
        assert_eq!((data.level_id, data.cur_round), (902, 2));
    }

    #[test]
    fn an_act_paying_no_coin_sends_no_coin_change_but_the_moved_run() {
        let mut harness = in_act();
        let player = harness.player;
        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.fight_in(SECOND_ACT_DUNGEON);
        harness.settle();
        harness.sent();

        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        let kinds: Vec<_> = harness.sent().iter().map(Packet::kind).collect();
        let expected = [
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(kinds, expected);
    }

    #[test]
    fn a_won_act_sends_its_coin_then_the_run_with_its_round_won_then_the_season_detail() {
        let mut harness = in_act();
        let player = harness.player;

        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        let sent = harness.sent();
        let expected = [
            RoleCombatCoinChangeNotify::KIND,
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(theater_kinds(&sent), expected);
        let run = sent
            .into_iter()
            .find_map(|packet| RoleCombatDataNotify::try_from(packet).ok());
        let run = run.and_then(|notify| notify.data).unwrap_or_default();
        let moved = (run.state, run.won_round_count);
        assert_eq!(moved, (RoleCombatState::READY_ENTER_FIGHT, 1));
    }

    #[test]
    fn the_last_won_act_sends_the_run_waiting_on_all_finish() {
        let mut harness = in_act();
        let player = harness.player;
        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.fight_in(SECOND_ACT_DUNGEON);
        harness.settle();
        harness.sent();

        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        let sent = harness.sent_of::<RoleCombatDataNotify>();
        let run = sent
            .last()
            .and_then(|notify| notify.data.clone())
            .unwrap_or_default();
        let moved = (run.state, run.won_round_count);
        assert_eq!(moved, (RoleCombatState::WAIT_ALL_FINISH, 2));
    }

    #[test]
    fn a_win_with_no_act_entered_has_no_info_and_pays_nothing() {
        let mut harness = in_act();
        let player = harness.player;
        on_act_settled(&mut harness.world, player, ActOutcome::Cancel, 95);

        let info = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        assert_eq!(info, None);
        assert!(harness.sent_of::<RoleCombatCoinChangeNotify>().is_empty());
    }

    #[test]
    fn a_lost_or_cancelled_act_has_no_info() {
        let mut harness = in_act();
        let player = harness.player;

        let lost = on_act_settled(&mut harness.world, player, ActOutcome::Fail, 95);
        let cancelled = on_act_settled(&mut harness.world, player, ActOutcome::Cancel, 95);

        assert_eq!((lost, cancelled), (None, None));
    }

    #[test]
    fn a_won_act_whose_coin_is_refused_pays_nothing_and_keeps_the_act() {
        let mut harness = in_act();
        let player = harness.player;
        let mut role_combat = harness.world.get_mut::<RoleCombat>(player).unwrap();
        role_combat.run.as_mut().unwrap().coin = u32::MAX;

        let info = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        assert_eq!(info, None);
        let run = harness.world.get::<RoleCombat>(player).unwrap().run.clone();
        assert_eq!(run.map(|run| (run.act, run.coin)), Some((1, u32::MAX)));
        assert!(harness.sent_of::<RoleCombatCoinChangeNotify>().is_empty());
    }

    #[test]
    fn a_lost_act_retried_in_the_same_dungeon_pays_once_when_won() {
        let mut harness = in_act();
        let player = harness.player;

        let lost = on_act_settled(&mut harness.world, player, ActOutcome::Fail, 95);
        crate::arrive_in_act(&mut harness.world, player, ACT_DUNGEON);
        let won = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        let again = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        assert_eq!(lost, None);
        assert_eq!(won.map(|info| info.coin_num), Some(ACT_COIN));
        assert_eq!(again, None);
        assert_eq!(harness.sent_of::<RoleCombatCoinChangeNotify>().len(), 1);
    }

    #[test]
    fn a_settle_outside_a_run_has_no_info() {
        let mut harness = Harness::new();
        let player = harness.player;

        assert_eq!(
            on_act_settled(&mut harness.world, player, ActOutcome::Success, 95),
            None
        );
    }
}
