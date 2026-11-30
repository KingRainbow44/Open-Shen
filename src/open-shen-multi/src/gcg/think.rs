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

impl ThinkTimes {
    /// A fresh draw for the wait; `first_action` marks the round's first Action wait.
    pub(crate) fn draw(&self, phase: Option<PhaseKind>, first_action: bool) -> Duration {
        let row = match self {
            Self::Fixed(_) if phase.is_none() => return Duration::ZERO,
            Self::Fixed(think) => return *think,
            Self::Rule(row) => row,
        };
        let Some([low, high]) = range(row, phase, first_action) else {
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

        assert_eq!(ThinkTimes::Rule(RULE_2).draw(None, false), Duration::ZERO);
        assert_eq!(fixed.draw(None, false), Duration::ZERO);
    }

    #[test]
    fn a_draw_is_whole_seconds_inside_the_range() {
        let times = ThinkTimes::Rule(RULE_2);

        for _ in 0..64 {
            let think = times.draw(Some(PhaseKind::Draw), false);

            assert_eq!(think.subsec_nanos(), 0);
            assert!((5..=7).contains(&think.as_secs()), "{think:?}");
        }
    }

    #[test]
    fn a_rule_without_a_row_waits_the_configured_time_in_every_tree_phase() {
        let fixed = ThinkTimes::Fixed(Duration::from_millis(1500));

        for phase in [PhaseKind::Draw, PhaseKind::Action] {
            assert_eq!(fixed.draw(Some(phase), true), Duration::from_millis(1500));
        }
    }
}
