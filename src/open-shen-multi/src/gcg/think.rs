//! The AI seat's delay before each operation, as official `GCGAIController::getThinkTime`.

use std::time::Duration;

use open_shen_gcg_engine::ai::PhaseKind;
use open_shen_resources::GcgRuleAiRow;
use rand::RngExt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ThinkTimes {
    /// `gcg.ai_think_ms`, for a rule without a `Server/Gcg/RuleAi.json` row.
    Fixed(Duration),
    Rule(GcgRuleAiRow),
}

/// The wait the AI seat thinks over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wait {
    pub(crate) phase: Option<PhaseKind>,
    /// The round's first Action wait.
    pub(crate) first_action: bool,
    /// A PvE intention seat, official `GCGMonsterController`.
    pub(crate) monster: bool,
}

impl ThinkTimes {
    /// A fresh draw for the wait; a wait no tree phase covers is answered at once.
    pub(crate) fn draw(&self, wait: Wait) -> Duration {
        let row = match self {
            Self::Fixed(_) if wait.phase.is_none() => return Duration::ZERO,
            Self::Fixed(think) => return *think,
            Self::Rule(row) => row,
        };
        if wait.monster && row.monster_think_ms != 0 {
            return Duration::from_millis(u64::from(row.monster_think_ms));
        }
        let Some([low, high]) = range(row, wait.phase, wait.first_action) else {
            return Duration::ZERO;
        };

        let secs = rand::rng().random_range(low.min(high)..=low.max(high));
        Duration::from_secs(u64::from(secs))
    }
}

/// The rule's `[min, max]` seconds for the wait; `None` for one no tree phase covers.
fn range(row: &GcgRuleAiRow, phase: Option<PhaseKind>, first_action: bool) -> Option<[u32; 2]> {
    let range = match phase? {
        PhaseKind::Draw => row.swap_think_secs,
        PhaseKind::Reroll => row.reroll_think_secs,
        PhaseKind::ChangeOnstage => row.onstage_think_secs,
        PhaseKind::Action if first_action => row.first_action_think_secs,
        PhaseKind::Action => row.later_action_think_secs,
    };

    Some(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE_2: GcgRuleAiRow = GcgRuleAiRow {
        rule_id: 2,
        reroll_think_secs: [0, 1],
        onstage_think_secs: [2, 4],
        swap_think_secs: [5, 7],
        first_action_think_secs: [3, 5],
        later_action_think_secs: [2, 4],
        monster_think_ms: 0,
    };

    const MONSTER_RULE: GcgRuleAiRow = GcgRuleAiRow {
        monster_think_ms: 3000,
        ..RULE_2
    };

    fn wait(phase: Option<PhaseKind>, first_action: bool) -> Wait {
        Wait {
            phase,
            first_action,
            monster: false,
        }
    }

    #[test]
    fn each_wait_reads_its_own_range_of_the_rule() {
        let cases = [
            (PhaseKind::Draw, false, [5, 7]),
            (PhaseKind::Reroll, false, [0, 1]),
            (PhaseKind::ChangeOnstage, false, [2, 4]),
            (PhaseKind::Action, true, [3, 5]),
            (PhaseKind::Action, false, [2, 4]),
        ];

        for (phase, first, expected) in cases {
            assert_eq!(
                range(&RULE_2, Some(phase), first),
                Some(expected),
                "{phase:?}"
            );
        }
    }

    #[test]
    fn a_wait_no_tree_phase_covers_is_answered_at_once() {
        let fixed = ThinkTimes::Fixed(Duration::from_millis(1500));

        assert_eq!(
            ThinkTimes::Rule(RULE_2).draw(wait(None, false)),
            Duration::ZERO
        );
        assert_eq!(fixed.draw(wait(None, false)), Duration::ZERO);
    }

    #[test]
    fn a_draw_is_whole_seconds_inside_the_range() {
        let times = ThinkTimes::Rule(RULE_2);

        for _ in 0..64 {
            let think = times.draw(wait(Some(PhaseKind::Draw), false));

            assert_eq!(think.subsec_nanos(), 0);
            assert!((5..=7).contains(&think.as_secs()), "{think:?}");
        }
    }

    #[test]
    fn a_rule_without_a_row_waits_the_configured_time_in_every_tree_phase() {
        let fixed = ThinkTimes::Fixed(Duration::from_millis(1500));

        for phase in [PhaseKind::Draw, PhaseKind::Action] {
            assert_eq!(
                fixed.draw(wait(Some(phase), true)),
                Duration::from_millis(1500)
            );
        }
    }

    #[test]
    fn a_monster_seat_waits_the_rules_flat_monster_time_for_every_wait() {
        let times = ThinkTimes::Rule(MONSTER_RULE);

        for phase in [None, Some(PhaseKind::Draw), Some(PhaseKind::Action)] {
            let monster = Wait {
                monster: true,
                ..wait(phase, true)
            };

            assert_eq!(times.draw(monster), Duration::from_secs(3), "{phase:?}");
        }
    }

    #[test]
    fn a_monster_seat_whose_rule_lacks_the_monster_time_thinks_as_any_ai() {
        let monster = Wait {
            monster: true,
            ..wait(Some(PhaseKind::Draw), false)
        };

        let think = ThinkTimes::Rule(RULE_2).draw(monster);

        assert!((5..=7).contains(&think.as_secs()), "{think:?}");
    }
}
