//! Encounter points, pure: the 7.x commission page's point bar and its claimable stages.

use open_shen_resources::DailyAttendanceConfig;
use open_shen_types::{GadgetId, Retcode, UnixMillis};

/// Today's points and claims, and the store that outlives the day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Attendance {
    pub points: u32,
    /// Stages claimed today, each one commission reward.
    pub taken: u32,
    /// Points earned past the daily max; never reset by the day.
    pub long_term: u32,
    /// When `points` and `taken` last started a day.
    pub day: UnixMillis,
    /// Resin spent today short of one more stage.
    pub resin_carry: u32,
}

/// What earns encounter points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointSource {
    /// The chest gadget opened.
    Chest(GadgetId),
    /// A finished parent quest that is not a commission.
    Quest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rules {
    pub daily_max: u32,
    /// Commission rewards a day, commissions and stages together.
    pub stages: u32,
    pub resin_per_stage: u32,
}

/// An opened chest's tier, as the 7.2 client labels it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChestTier {
    Common,
    Exquisite,
    Precious,
    Luxurious,
}

impl ChestTier {
    /// By the client's label, else the `_Lv` digit as official 3.4 labels it: 2 and 3 exquisite,
    /// 4 precious, 5 luxurious, anything else common.
    pub(crate) fn of(label: &str, json_name: &str) -> Self {
        let level = json_name
            .rsplit_once("_Lv")
            .and_then(|(_, level)| level.chars().next());
        match (label, level) {
            ("Common Chest", _) => Self::Common,
            ("Exquisite Chest", _) => Self::Exquisite,
            ("Precious Chest", _) => Self::Precious,
            ("Luxurious Chest", _) => Self::Luxurious,
            (_, Some('2' | '3')) => Self::Exquisite,
            (_, Some('4')) => Self::Precious,
            (_, Some('5')) => Self::Luxurious,
            _ => Self::Common,
        }
    }

    pub(crate) fn points(self, config: &DailyAttendanceConfig) -> u32 {
        match self {
            Self::Common => config.common_chest_point,
            Self::Exquisite => config.exquisite_chest_point,
            Self::Precious => config.precious_chest_point,
            Self::Luxurious => config.luxurious_chest_point,
        }
    }
}

impl Rules {
    fn per_stage(self) -> u32 {
        self.daily_max.checked_div(self.stages).unwrap_or(0)
    }
}

impl Attendance {
    pub(crate) fn earn(&mut self, rules: Rules, points: u32) {
        let today = points.min(rules.daily_max.saturating_sub(self.points));
        self.points += today;
        self.long_term = self.long_term.saturating_add(points - today);
    }

    /// The 7.2 client's `points / (daily_max / stages)`.
    pub(crate) fn reached(&self, rules: Rules) -> u32 {
        let reached = self.points.checked_div(rules.per_stage()).unwrap_or(0);
        reached.min(rules.stages)
    }

    /// The 7.2 client's rule: stage `i` is open while `i + 1 <= taken + stages - finished_num`.
    pub(crate) fn claimable(&self, rules: Rules, finished_num: u32) -> u32 {
        let open = rules.stages.saturating_sub(finished_num);
        self.reached(rules).min(open).saturating_sub(self.taken)
    }

    /// Claims every claimable stage at once.
    pub(crate) fn take(&mut self, rules: Rules, finished_num: u32) -> Result<u32, Retcode> {
        if finished_num.saturating_add(self.taken) >= rules.stages {
            return Err(Retcode::DAILY_ATTENDANCE_REWARD_MAX);
        }
        let count = self.claimable(rules, finished_num);
        if count == 0 {
            return Err(Retcode::FAIL);
        }

        self.taken += count;

        Ok(count)
    }

    /// Each `resin_per_stage` spent moves one stage of points from the store onto today's bar.
    pub(crate) fn spend_resin(&mut self, rules: Rules, resin: u32) {
        self.resin_carry = self.resin_carry.saturating_add(resin);
        let stages = self
            .resin_carry
            .checked_div(rules.resin_per_stage)
            .unwrap_or(0);
        self.resin_carry -= stages * rules.resin_per_stage;

        let room = rules.daily_max.saturating_sub(self.points);
        let moved = stages.saturating_mul(rules.per_stage());
        let moved = moved.min(self.long_term).min(room);
        self.points += moved;
        self.long_term -= moved;
    }

    pub(crate) fn new_day(&mut self, now: UnixMillis) {
        self.points = 0;
        self.taken = 0;
        self.day = now;
        self.resin_carry = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules {
        daily_max: 1600,
        stages: 4,
        resin_per_stage: 30,
    };

    fn with_points(points: u32) -> Attendance {
        Attendance {
            points,
            ..Attendance::default()
        }
    }

    #[test]
    fn points_past_the_daily_max_go_to_the_long_term_store() {
        let mut attendance = with_points(1500);

        attendance.earn(RULES, 250);
        attendance.earn(RULES, 40);

        assert_eq!(attendance.points, 1600);
        assert_eq!(attendance.long_term, 190);
    }

    #[test]
    fn a_stage_is_reached_at_each_share_of_the_daily_max() {
        let reached = |points| with_points(points).reached(RULES);

        assert_eq!((reached(0), reached(399)), (0, 0));
        assert_eq!((reached(400), reached(799)), (1, 1));
        assert_eq!(reached(1600), 4);
        assert_eq!(with_points(100).reached(Rules { stages: 0, ..RULES }), 0);
    }

    #[test]
    fn stages_and_commission_rewards_share_the_daily_cap() {
        let full = with_points(1600);
        let claimed = Attendance { taken: 1, ..full };

        assert_eq!(full.claimable(RULES, 0), 4);
        assert_eq!(full.claimable(RULES, 3), 1);
        assert_eq!(full.claimable(RULES, 4), 0);
        assert_eq!(claimed.claimable(RULES, 2), 1);
        assert_eq!(with_points(800).claimable(RULES, 3), 1);
    }

    #[test]
    fn taking_claims_every_reached_stage_once() {
        let mut attendance = with_points(900);

        let first = attendance.take(RULES, 1);
        let again = attendance.take(RULES, 1);

        assert_eq!(first, Ok(2));
        assert_eq!(again, Err(Retcode::FAIL));
        assert_eq!(attendance.taken, 2);
    }

    #[test]
    fn taking_at_the_shared_cap_is_refused_with_reward_max() {
        let mut attendance = Attendance {
            taken: 1,
            ..with_points(1600)
        };

        assert_eq!(
            attendance.take(RULES, 3),
            Err(Retcode::DAILY_ATTENDANCE_REWARD_MAX)
        );
        assert_eq!(attendance.taken, 1);
    }

    #[test]
    fn a_new_day_clears_points_and_claims_but_keeps_the_long_term_store() {
        let mut attendance = Attendance {
            points: 1600,
            taken: 2,
            long_term: 300,
            day: UnixMillis(1),
            resin_carry: 20,
        };
        attendance.new_day(UnixMillis(2));
        let expected = Attendance {
            long_term: 300,
            day: UnixMillis(2),
            ..Attendance::default()
        };
        assert_eq!(attendance, expected);
    }

    #[test]
    fn a_chest_takes_its_label_else_its_level_and_one_with_neither_counts_as_common() {
        let tier = |name| ChestTier::of("", name);

        assert_eq!(tier("SceneObj_Chest_Default_Lv1"), ChestTier::Common);
        assert_eq!(tier("SceneObj_Chest_Locked_Lv2"), ChestTier::Exquisite);
        assert_eq!(tier("SceneObj_Chest_Bramble_Lv3"), ChestTier::Exquisite);
        assert_eq!(tier("SceneObj_Chest_Default_Lv4"), ChestTier::Precious);
        assert_eq!(tier("SceneObj_Chest_Locked_Lv4_V70"), ChestTier::Precious);
        assert_eq!(tier("SceneObj_Chest_Default_Lv5"), ChestTier::Luxurious);
        assert_eq!(
            tier("SceneObj_Chest_Default_Lv5_UnderWater"),
            ChestTier::Luxurious
        );
        assert_eq!(tier("SceneObj_Chest_Relic"), ChestTier::Common);

        let common = ChestTier::of("Common Chest", "SceneObj_Chest_Default_Lv2");
        let precious = ChestTier::of("Precious Chest", "SceneObj_Chest_NormalChest");
        let no_label = ChestTier::of("SceneObj_Chest_Default_Lv5", "SceneObj_Chest_Default_Lv5");
        assert_eq!((common, precious), (ChestTier::Common, ChestTier::Precious));
        assert_eq!(no_label, ChestTier::Luxurious);
    }

    #[test]
    fn spent_resin_moves_one_stage_per_resin_price_from_the_store() {
        let mut attendance = Attendance {
            long_term: 2000,
            ..with_points(0)
        };

        attendance.spend_resin(RULES, 40);
        let after_forty = (attendance.points, attendance.resin_carry);
        attendance.spend_resin(RULES, 80);

        assert_eq!(after_forty, (400, 10));
        assert_eq!((attendance.points, attendance.long_term), (1600, 400));
        assert_eq!(attendance.resin_carry, 0);
    }

    #[test]
    fn spent_resin_moves_no_more_than_the_store_holds_or_the_bar_has_room_for() {
        let mut short_store = Attendance {
            long_term: 100,
            ..with_points(0)
        };
        let mut nearly_full = Attendance {
            long_term: 1000,
            ..with_points(1500)
        };

        short_store.spend_resin(RULES, 60);
        nearly_full.spend_resin(RULES, 30);

        assert_eq!((short_store.points, short_store.long_term), (100, 0));
        assert_eq!((nearly_full.points, nearly_full.long_term), (1600, 900));
    }
}
