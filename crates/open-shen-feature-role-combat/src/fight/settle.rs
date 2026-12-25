use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    RoleCombatActResult, RoleCombatCoinChangeReason, RoleCombatLevelTarget,
    RoleCombatSelectForbidReason, RoleCombatSettleInfo,
};
use open_shen_resources::RoleCombatTables;
use tracing::{debug, warn};

use crate::fight::target::{level_targets, settled_targets};
use crate::fight::{act_team, act_under_way};
use crate::handlers::{change_coin, notify_data, notify_detail, run};
use crate::record::close_run;
use crate::run::{RoleCombat, Run, RunState};
use crate::watchers::report_won_round;
use crate::wire::{guid_of, offer_guids};

/// How an act's dungeon ended, as the game's seam reads it from the dungeon settle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActOutcome {
    Success,
    Fail,
    /// A stage quit or a scene teardown.
    Cancel,
}

/// What the game's seam knows of an act that ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActReport {
    pub outcome: ActOutcome,
    /// The fight's own seconds, without the way in.
    pub use_time: u32,
    /// The monolith's percent left, 0 in an act without one.
    pub guard_hp: u32,
}

struct WonAct {
    /// `None` for an arcana act, which is no round.
    round: Option<u32>,
    /// What the act itself pays, as its page shows it.
    coin: i64,
    /// What the run's caches take of it.
    loss: i64,
    /// What they pay on top, each on its own.
    bonuses: [i64; 2],
    reason: RoleCombatCoinChangeReason,
    targets: Vec<RoleCombatLevelTarget>,
}

/// Ends the act under way.
///
/// A won one pays its coin once and moves on. The end page needs the settle's info, lost or won.
pub fn on_act_settled(
    world: &mut World,
    player: Entity,
    report: ActReport,
) -> Option<RoleCombatSettleInfo> {
    let lost = report.outcome == ActOutcome::Fail && act_under_way(world, player);
    let team_guid_list = team_guids(world, player);
    let Some(won) = end_act(world, player, &report) else {
        return lost.then(|| RoleCombatSettleInfo {
            team_guid_list,
            ..lost_info(world, player, &report)
        });
    };

    pay(world, player, won.coin + won.loss, won.reason);
    for bonus in won.bonuses {
        pay_bonus(world, player, bonus);
    }
    if let Some(round) = won.round {
        report_won_round(world, player, round);
    }
    if run(world, player).is_some_and(Run::is_finished) {
        close_run(world, player);
    }
    notify_detail(world, player);

    let run = world.get::<RoleCombat>(player)?.run.as_ref()?;
    // The client reads `act_result` only with the flag.
    let is_run_finished = run.state == RunState::WaitAllFinish;
    let act_result = is_run_finished.then(|| RoleCombatActResult {
        difficulty_id: run.difficulty.0,
        ..RoleCombatActResult::default()
    });

    Some(RoleCombatSettleInfo {
        act_result,
        is_run_finished,
        difficulty_id: run.difficulty.0,
        coin_num: u32::try_from(won.coin).unwrap_or(0),
        use_time: report.use_time,
        target_list: won.targets,
        avatar_guid_list: offer_guids(world, player, run),
        forbid_reason: forbid_reason(run),
        team_guid_list,
        ..RoleCombatSettleInfo::default()
    })
}

/// The act's team, for the end page's cast row. The last win drops the run that holds it.
fn team_guids(world: &World, player: Entity) -> Vec<u64> {
    act_team(world, player)
        .into_iter()
        .filter_map(|source| guid_of(world, player, source))
        .map(|guid| guid.0)
        .collect()
}

fn lost_info(world: &World, player: Entity, report: &ActReport) -> RoleCombatSettleInfo {
    RoleCombatSettleInfo {
        difficulty_id: run(world, player).map_or(0, |run| run.difficulty.0),
        use_time: report.use_time,
        ..RoleCombatSettleInfo::default()
    }
}

/// Why the act end page offers no alternate, `NONE` while it does.
///
/// The last act needs one too, as the client leaves its text blank on `NONE`.
fn forbid_reason(run: &Run) -> RoleCombatSelectForbidReason {
    if !run.offers.is_empty() {
        RoleCombatSelectForbidReason::NONE
    } else if run.alternates.is_empty() {
        RoleCombatSelectForbidReason::ALL_AVATAR_SELECTED
    } else if run.is_finished() {
        RoleCombatSelectForbidReason::CANDIDATE_AVATAR_NUM_ZERO
    } else {
        RoleCombatSelectForbidReason::CHANCE_FORBIDDEN
    }
}

/// The won act's coin and targets once the run moved past it.
///
/// `None` for no win or a refused coin.
fn end_act(world: &mut World, player: Entity, report: &ActReport) -> Option<WonAct> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.role_combat();

    world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let mut role_combat = world.get_mut::<RoleCombat>(player)?;
        // The fight is unsaved, so only a win that moves the run marks the save.
        let run = role_combat.bypass_change_detection().run.as_mut()?;
        let act = run.end_act(report.outcome)?;
        let has_star =
            !run.targets.is_empty() && run.targets.iter().all(|target| target.is_finished(report));
        let level_coin = tables.levels.get(act.level).map_or(0, |level| level.coin);
        let coin = i64::from(level_coin) + target_coin(run, report);
        let loss = i64::from(run.effects.act_coin);
        if let Err(retcode) = run.coin_after(coin + loss) {
            warn!(
                "act {act:?} stays unpaid and unfinished: its {coin} coin is refused, {retcode:?}"
            );
            return None;
        }

        let bonuses = [
            i64::from(run.effects.run_coin),
            i64::from(run.take_marked_coin()),
        ];
        let targets = settled_targets(&run.targets, report);
        run.move_on(tables, has_star, &mut rng);
        let round = (!act.is_tarot()).then_some(run.won_rounds);
        role_combat.set_changed();

        let reason = if act.is_tarot() {
            RoleCombatCoinChangeReason::TAROT_LEVEL_REWARD
        } else {
            RoleCombatCoinChangeReason::LEVEL_REWARD
        };

        Some(WonAct { round, coin, loss, bonuses, reason, targets })
    })
}

fn target_coin(run: &Run, report: &ActReport) -> i64 {
    let targets: u32 = run
        .targets
        .iter()
        .filter(|target| target.is_finished(report))
        .map(|target| target.coin)
        .sum();

    i64::from(targets)
}

/// The moved run goes out after its coin change when the act paid any.
fn pay(world: &mut World, player: Entity, coin: i64, reason: RoleCombatCoinChangeReason) {
    if coin == 0 {
        notify_data(world, player);
        return;
    }

    if let Err(retcode) = change_coin(world, player, coin, reason) {
        debug!("act reward of {coin} coin refused: {retcode:?}");
        notify_data(world, player);
    }
}

fn pay_bonus(world: &mut World, player: Entity, coin: i64) {
    let reason = RoleCombatCoinChangeReason::CHANCE_EFFECT;
    if let Err(retcode) = change_coin(world, player, coin, reason) {
        debug!("a cache's {coin} coin for the act is refused: {retcode:?}");
    }
}

/// The targets of the act just entered, each counted from 0.
pub(crate) fn reset_targets(run: &mut Run, tables: &RoleCombatTables) {
    run.targets = level_targets(tables, run.act.level);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        RoleCombatCoinChangeNotify, RoleCombatDataNotify, RoleCombatScheduleDetailNotify,
        RoleCombatState,
    };
    use open_shen_proto::{Command, Packet};

    use super::*;
    use crate::fight::target::{ReactionKind, count_kill, count_reaction};
    use crate::record::SeasonRecord;
    use crate::run::Effects;
    use crate::testing::*;

    fn settle(harness: &mut Harness, outcome: ActOutcome) -> Option<RoleCombatSettleInfo> {
        let player = harness.player;
        let report = ActReport { outcome, use_time: TIME_LIMIT, guard_hp: 0 };
        let info = on_act_settled(&mut harness.world, player, report);
        harness.settle();

        info
    }

    fn run_of(harness: &Harness) -> Run {
        let role_combat = harness.world.get::<RoleCombat>(harness.player).unwrap();

        role_combat.run.clone().unwrap()
    }

    /// Finishes the first act's targets by hand.
    fn reach_the_star(harness: &mut Harness) {
        let player = harness.player;
        for _ in 0..KILL_COUNT {
            count_kill(&mut harness.world, player);
        }
        for _ in 0..SWIRL_COUNT {
            count_reaction(&mut harness.world, player, ReactionKind::Swirl);
        }
    }

    #[test]
    fn a_won_act_reports_its_coin_time_targets_and_the_alternates_to_pick() {
        let mut harness = in_act();

        let info = settle(&mut harness, ActOutcome::Success).unwrap();

        assert_eq!((info.coin_num, info.use_time), (LEVEL_COIN, TIME_LIMIT));
        let targets: Vec<_> = info
            .target_list
            .iter()
            .map(|target| (target.target_id, target.is_finish))
            .collect();
        assert_eq!(
            targets,
            [
                (TIME_TARGET, true),
                (KILL_TARGET, false),
                (SWIRL_TARGET, false)
            ]
        );
        assert_eq!(info.avatar_guid_list, [harness.guid(ALTERNATE).0]);
        assert_eq!(info.forbid_reason, RoleCombatSelectForbidReason::NONE);
        assert_eq!(info.act_result, None);
    }

    #[test]
    fn every_target_reached_earns_the_round_s_star_and_their_coin() {
        let mut harness = in_act();
        reach_the_star(&mut harness);

        let info = settle(&mut harness, ActOutcome::Success).unwrap();

        assert_eq!(info.coin_num, LEVEL_COIN + SWIRL_COIN);
        assert_eq!(run_of(&harness).star_rounds, [1]);
    }

    #[test]
    fn a_won_act_pays_once_then_sends_the_moved_run_and_the_season() {
        let mut harness = in_act();

        settle(&mut harness, ActOutcome::Success);
        let sent = harness.sent();
        let again = settle(&mut harness, ActOutcome::Success);

        assert_eq!(again, None);
        assert!(theater_kinds(&harness.sent()).is_empty());
        let expected = [
            RoleCombatCoinChangeNotify::KIND,
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(theater_kinds(&sent), expected);
        let packets = || sent.iter().cloned();
        let coin = packets().find_map(|p: Packet| RoleCombatCoinChangeNotify::try_from(p).ok());
        let coin = coin.map(|notify| (notify.reason, notify.coin));
        let reason = RoleCombatCoinChangeReason::LEVEL_REWARD;
        assert_eq!(coin, Some((reason, OPENING_COIN + LEVEL_COIN)));
        let data = packets().find_map(|p: Packet| RoleCombatDataNotify::try_from(p).ok());
        let data = data.and_then(|notify| notify.data).unwrap();
        assert_eq!(data.state, RoleCombatState::READY_SELECT_AVATAR);
        assert_eq!(data.won_round_count, 1);
    }

    #[test]
    fn a_cache_takes_from_the_act_s_coin_and_adds_its_own_apart() {
        let mut harness = in_act();
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        let run = role_combat.run.as_mut().unwrap();
        run.team = vec![FURINA];
        run.effects = Effects {
            run_coin: 15,
            act_coin: -20,
            marked: Some(FURINA),
            marked_coin: 5,
            ..Effects::default()
        };

        let info = settle(&mut harness, ActOutcome::Success).unwrap();

        let paid: Vec<_> = harness
            .sent_of::<RoleCombatCoinChangeNotify>()
            .iter()
            .map(|notify| (notify.reason, notify.coin))
            .collect();
        let act = OPENING_COIN + LEVEL_COIN - 20;
        let effect = RoleCombatCoinChangeReason::CHANCE_EFFECT;
        assert_eq!(info.coin_num, LEVEL_COIN);
        assert_eq!(
            paid,
            [
                (RoleCombatCoinChangeReason::LEVEL_REWARD, act),
                (effect, act + 15),
                (effect, act + 20),
            ]
        );
        let kept = Effects { run_coin: 15, ..Effects::default() };
        assert_eq!(run_of(&harness).effects, kept);
    }

    #[test]
    fn the_last_won_act_carries_the_run_s_result() {
        let mut harness = in_act();
        settle(&mut harness, ActOutcome::Success);
        harness.fight_next();

        let info = settle(&mut harness, ActOutcome::Success).unwrap();

        assert_ne!(info.forbid_reason, RoleCombatSelectForbidReason::NONE);
        assert_eq!(
            (
                info.is_run_finished,
                info.act_result.map(|result| result.difficulty_id)
            ),
            (true, Some(DIFFICULTY))
        );
        assert_eq!(run_of(&harness).state, RunState::WaitAllFinish);
        let record = harness.world.get::<SeasonRecord>(harness.player).unwrap();
        assert_eq!((record.best_round, record.finished_runs), (2, 1));
    }

    #[test]
    fn a_lost_act_opens_its_end_page_a_quit_one_does_not_and_neither_pays() {
        for (outcome, has_page) in [(ActOutcome::Fail, true), (ActOutcome::Cancel, false)] {
            let mut harness = in_act();

            let info = settle(&mut harness, outcome);

            let shown = info.map(|info| (info.coin_num, info.use_time, info.difficulty_id));
            let page = (0, TIME_LIMIT, run_of(&harness).difficulty.0);
            assert_eq!(shown, has_page.then_some(page), "{outcome:?}");
            assert_eq!(run_of(&harness).coin, OPENING_COIN);
        }
    }

    #[test]
    fn a_won_and_a_lost_act_name_the_team_that_fought() {
        for outcome in [ActOutcome::Success, ActOutcome::Fail] {
            let mut harness = in_act();
            let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
            role_combat.run.as_mut().unwrap().team = vec![FURINA];

            let info = settle(&mut harness, outcome).unwrap();

            assert_eq!(info.team_guid_list, [harness.guid(FURINA).0], "{outcome:?}");
        }
    }

    #[test]
    fn a_lost_act_retried_in_the_same_dungeon_pays_once_when_won() {
        let mut harness = in_act();
        let player = harness.player;
        settle(&mut harness, ActOutcome::Fail);
        crate::arrive_in_act(&mut harness.world, player, ACT_DUNGEON);

        let won = settle(&mut harness, ActOutcome::Success);
        let again = settle(&mut harness, ActOutcome::Success);

        assert_eq!(won.map(|info| info.coin_num), Some(LEVEL_COIN));
        assert_eq!(again, None);
    }

    #[test]
    fn a_won_act_whose_coin_is_refused_pays_nothing_and_keeps_the_round() {
        let mut harness = in_act();
        let player = harness.player;
        let mut role_combat = harness.world.get_mut::<RoleCombat>(player).unwrap();
        role_combat.run.as_mut().unwrap().coin = u32::MAX;

        let info = settle(&mut harness, ActOutcome::Success);

        assert_eq!(info, None);
        assert_eq!(
            (run_of(&harness).won_rounds, run_of(&harness).coin),
            (0, u32::MAX)
        );
    }

    #[test]
    fn a_settle_outside_a_run_has_no_info() {
        let mut harness = Harness::new();

        assert_eq!(settle(&mut harness, ActOutcome::Success), None);
        assert_eq!(settle(&mut harness, ActOutcome::Fail), None);
    }
}
