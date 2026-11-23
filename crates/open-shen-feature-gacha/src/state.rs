//! Per-player wish state: the random echo, one record per pity key and the daily count.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::GuaranteeReset;
use open_shen_types::UnixMillis;

use crate::roll::{GuaranteeRule, PityState};
use crate::types::PityKey;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GachaState {
    /// Echoed by `DoGachaReq.gacha_random`, so a stale wish screen is refused.
    pub random: u32,
    pub records: BTreeMap<PityKey, GachaRecord>,
    pub daily: DailyCount,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GachaRecord {
    pub pity: PityState,
    pub schedule_id: u32,
    pub schedule_total: u32,
    /// Official `cur_schedule_daily_gacha_times`: today's pulls on this schedule.
    pub schedule_daily: u32,
    pub total_ten: u32,
    pub new_wish: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DailyCount {
    pub day_start: UnixMillis,
    pub times: u32,
}

impl GachaRecord {
    /// Official `refreshGachaRecord`: only the banner's rules stay; a new schedule clears the wish.
    pub fn switch_schedule(&mut self, schedule_id: u32, rules: &[GuaranteeRule]) {
        let listed = |id: &u32| rules.iter().any(|rule| rule.id == *id);
        self.pity.guarantees.retain(|id, _| listed(id));
        self.pity.triggered.retain(listed);

        let changed = self.schedule_id != schedule_id;
        for rule in rules {
            let fresh = !self.pity.guarantees.contains_key(&rule.id);
            let reset = changed && rule.reset == GuaranteeReset::ScheduleChange;
            if fresh || reset {
                self.pity.guarantees.insert(rule.id, 0);
                self.pity.triggered.remove(&rule.id);
            }
        }
        if !changed {
            return;
        }

        self.schedule_id = schedule_id;
        self.schedule_total = 0;
        self.schedule_daily = 0;
        self.pity.wish = None;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_resources::GuaranteeKind;
    use open_shen_types::ItemId;

    use super::*;
    use crate::roll::Wish;
    use crate::types::Rarity;

    fn rule(id: u32, reset: GuaranteeReset) -> GuaranteeRule {
        GuaranteeRule {
            id,
            priority: id,
            kind: GuaranteeKind::NCount,
            times: 10,
            item: None,
            rarity: Some(Rarity::S4),
            item_types: Vec::new(),
            parent_type_weights: Vec::new(),
            reset,
        }
    }

    fn record() -> GachaRecord {
        let mut record = GachaRecord {
            schedule_id: 1,
            schedule_total: 40,
            schedule_daily: 4,
            ..GachaRecord::default()
        };
        record.pity.guarantees = BTreeMap::from([(0, 7), (1, 7)]);
        record.pity.triggered = BTreeSet::from([0, 1]);
        record.pity.wish = Some(Wish {
            item: ItemId(11501),
            progress: 1,
        });
        record
    }

    #[test]
    fn a_schedule_change_resets_only_rules_marked_schedule_change() {
        let rules = [
            rule(0, GuaranteeReset::Never),
            rule(1, GuaranteeReset::ScheduleChange),
        ];
        let mut record = record();

        record.switch_schedule(2, &rules);

        assert_eq!(record.pity.guarantees, BTreeMap::from([(0, 7), (1, 0)]));
        assert_eq!(record.pity.triggered, BTreeSet::from([0]));
        assert_eq!((record.schedule_id, record.schedule_total), (2, 0));
        assert_eq!(record.schedule_daily, 0);
    }

    #[test]
    fn a_refresh_drops_rules_the_banner_lacks_and_counts_new_ones_from_zero() {
        let mut record = record();

        record.switch_schedule(
            1,
            &[
                rule(1, GuaranteeReset::Never),
                rule(5, GuaranteeReset::Never),
            ],
        );

        assert_eq!(record.pity.guarantees, BTreeMap::from([(1, 7), (5, 0)]));
        assert_eq!(record.pity.triggered, BTreeSet::from([1]));
        assert_eq!(record.schedule_total, 40);
    }

    #[test]
    fn any_schedule_change_clears_the_wish() {
        let mut record = record();

        record.switch_schedule(1, &[]);
        let same = record.pity.wish;
        record.switch_schedule(2, &[]);

        assert!(same.is_some());
        assert_eq!(record.pity.wish, None);
    }
}
