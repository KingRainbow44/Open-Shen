//! An avatar's own capture net (7.2 Linnea's), spent per catch and refilled each week.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_types::UnixMillis;

use crate::state::WidgetState;

/// Fandom wiki: five catches a week; past them the net only startles the animal.
pub const NETS_PER_WEEK: u32 = 5;

/// The week's catches and the last one's time, which dates the week they count in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvatarNets {
    pub used: u32,
    pub last_use: Option<UnixMillis>,
}

impl AvatarNets {
    /// Spends one of the week's nets; false once they are gone, until Monday's reset.
    pub fn take(&mut self, now: UnixMillis, rules: DailyRules) -> bool {
        if self
            .last_use
            .is_some_and(|last| next_week_start(last, rules) <= now)
        {
            self.used = 0;
        }
        if self.used >= NETS_PER_WEEK {
            return false;
        }

        self.used += 1;
        self.last_use = Some(now);

        true
    }
}

/// `AvatarNets::take` on the player's nets at the wall clock's now.
pub fn take(world: &mut World, player: Entity) -> bool {
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let Some(mut state) = world.get_mut::<WidgetState>(player) else {
        return false;
    };
    state.avatar_nets.take(now, rules)
}

/// Official `getWeekTime + 604800`: the next Monday at the reset hour, local time.
fn next_week_start(now: UnixMillis, rules: DailyRules) -> UnixMillis {
    let reset = i64::from(rules.reset_hour) * 3_600_000;
    let monday = rules.timezone.monday(now, reset);
    rules.timezone.day_start(monday + 7, reset)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_MS: u64 = 86_400_000;

    /// 2026-11-23 04:00 at UTC+8, a Monday.
    const MONDAY_RESET: UnixMillis = UnixMillis(1_795_377_600_000);

    fn rules() -> DailyRules {
        DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        }
    }

    fn at(days: u64) -> UnixMillis {
        UnixMillis(MONDAY_RESET.0 + days * DAY_MS)
    }

    #[test]
    fn five_nets_a_week_and_no_sixth() {
        let mut nets = AvatarNets::default();

        let taken: Vec<bool> = (0..6).map(|day| nets.take(at(day), rules())).collect();

        assert_eq!(taken, [true, true, true, true, true, false]);
        assert_eq!(nets.used, NETS_PER_WEEK);
    }

    #[test]
    fn the_nets_refill_at_the_next_monday_reset() {
        let mut nets = AvatarNets {
            used: NETS_PER_WEEK,
            last_use: Some(at(2)),
        };
        let sunday_night = UnixMillis(at(7).0 - 1);

        let before = nets.take(sunday_night, rules());
        let after = nets.take(at(7), rules());

        assert!(!before);
        assert!(after);
        assert_eq!(nets.used, 1);
        assert_eq!(nets.last_use, Some(at(7)));
    }

    #[test]
    fn a_rewound_clock_keeps_the_later_week_s_count() {
        let mut nets = AvatarNets {
            used: NETS_PER_WEEK,
            last_use: Some(at(8)),
        };

        assert!(!nets.take(at(3), rules()));
    }
}
