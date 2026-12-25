//! The won rounds and ended runs player-watcher hears of.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{Step, WatcherConfig, report_with};
use open_shen_resources::WatcherTriggerType;

#[derive(Clone, Copy, Debug)]
enum RoundReport {
    /// The round just won.
    Won(u32),
    /// How many rounds an ended run won.
    RunEnded(u32),
}

pub(crate) fn report_won_round(world: &mut World, player: Entity, round: u32) {
    report(world, player, RoundReport::Won(round));
}

pub(crate) fn report_ended_run(world: &mut World, player: Entity, won_rounds: u32) {
    report(world, player, RoundReport::RunEnded(won_rounds));
}

fn report(world: &mut World, player: Entity, report: RoundReport) {
    let kind = WatcherTriggerType::RoleCombatFinishRound;
    report_with(world, player, kind, &report, finish_round);
}

/// `["8", "1", "1"]`: the round, then 1 for a watcher that waits until the run ends.
///
/// The third is 1 on the passes since 6.2 with the same text, and isn't read.
fn finish_round(config: &WatcherConfig, report: &RoundReport) -> Option<Step> {
    let round = config.param(0)?;
    let waits_for_end = config.param(1) == Some(1);
    let is_met = match *report {
        RoundReport::Won(won) => !waits_for_end && won == round,
        RoundReport::RunEnded(won_rounds) => waits_for_end && won_rounds >= round,
    };

    is_met.then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind, add, progress};
    use open_shen_resources::TypeName;

    use crate::fight::settle::{ActOutcome, ActReport, on_act_settled};
    use crate::handlers::surrender;
    use crate::testing::*;

    use super::*;

    /// 7.3's "Opening Night" and this pass's Theater mission, both asked for round 1 here.
    const ACHIEVEMENT: WatcherId = WatcherId::new(WatcherKind::Achievement, 82210);
    const MISSION: WatcherId = WatcherId::new(WatcherKind::BattlePass, 40412);

    fn config(params: [&str; 3]) -> WatcherConfig {
        let [round, waits_for_end, unread] = params;
        WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::RoleCombatFinishRound),
            params: [round, waits_for_end, unread, "", ""].map(Box::from),
            progress: 1,
        }
    }

    fn progress_of(harness: &Harness) -> [u32; 2] {
        [ACHIEVEMENT, MISSION].map(|id| {
            let progress = progress(&harness.world, harness.player, id);
            progress.unwrap().cur
        })
    }

    #[test]
    fn a_won_round_counts_at_once_and_for_the_battle_pass_once_the_run_ends() {
        let mut harness = in_act();
        let player = harness.player;
        add(
            &mut harness.world,
            player,
            ACHIEVEMENT,
            &config(["1", "", ""]),
        );
        add(
            &mut harness.world,
            player,
            MISSION,
            &config(["1", "1", "1"]),
        );

        let report = ActReport {
            outcome: ActOutcome::Success,
            use_time: 1,
            guard_hp: 0,
        };
        on_act_settled(&mut harness.world, player, report);
        harness.settle();
        let won = progress_of(&harness);
        surrender(&mut harness.world, player);
        harness.settle();

        assert_eq!(won, [1, 0]);
        assert_eq!(progress_of(&harness), [1, 1]);
    }

    #[test]
    fn a_run_ended_short_of_the_round_or_past_it_counts_only_when_it_got_there() {
        let mission = config(["8", "1", "1"]);

        let steps = [7, 8, 10].map(|won| finish_round(&mission, &RoundReport::RunEnded(won)));

        assert_eq!(steps, [None, Some(Step::Add(1)), Some(Step::Add(1))]);
    }
}
