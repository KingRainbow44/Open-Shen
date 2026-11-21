//! Per-player wish state: the random echo, one record per pity key and the daily count.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::GuaranteeReset;
use open_shen_types::UnixMillis;

use crate::roll::{GuaranteeRule, PityState};
use crate::types::{GachaType, PityKey, is_weapon_banner};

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
    pub total_ten: u32,
    pub new_wish: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DailyCount {
    pub day_start: UnixMillis,
    pub times: u32,
}

impl GachaRecord {
    /// Official `refreshGachaRecord`: counters of rules outside `guarantees` go on every call.
    pub fn switch_schedule(
        &mut self,
        schedule_id: u32,
        guarantees: &[GuaranteeRule],
        gacha_type: GachaType,
    ) {
        let kept = |id: &u32| guarantees.iter().any(|rule| rule.id == *id);
        self.pity.guarantees.retain(|id, _| kept(id));
        if self.schedule_id == schedule_id {
            return;
        }

        self.schedule_id = schedule_id;
        self.schedule_total = 0;
        for rule in guarantees {
            if rule.reset == GuaranteeReset::ScheduleChange {
                self.pity.guarantees.remove(&rule.id);
            }
        }
        if is_weapon_banner(gacha_type) {
            self.pity.wish = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GuaranteeKind;
    use open_shen_types::ItemId;

    use super::*;
    use crate::roll::Wish;
    use crate::types::Rarity;

    fn rule(id: u32, reset: GuaranteeReset) -> GuaranteeRule {
        GuaranteeRule {
            id,
            kind: GuaranteeKind::NCount,
            count: 10,
            rarity: Rarity::S4,
            reset,
        }
    }

    fn record() -> GachaRecord {
        let mut record = GachaRecord {
            schedule_id: 1,
            schedule_total: 40,
            ..GachaRecord::default()
        };
        record.pity.guarantees = BTreeMap::from([(0, 7), (1, 7)]);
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

        record.switch_schedule(2, &rules, GachaType::ActivityAvatar);

        assert_eq!(record.pity.guarantees, BTreeMap::from([(0, 7)]));
        assert_eq!((record.schedule_id, record.schedule_total), (2, 0));
        assert!(record.pity.wish.is_some());
    }

    #[test]
    fn a_refresh_drops_counters_of_rules_the_banner_lacks() {
        let mut record = record();

        record.switch_schedule(
            1,
            &[rule(1, GuaranteeReset::Never)],
            GachaType::ActivityAvatar,
        );

        assert_eq!(record.pity.guarantees, BTreeMap::from([(1, 7)]));
    }

    #[test]
    fn a_weapon_schedule_change_clears_the_wish() {
        let mut record = record();

        record.switch_schedule(1, &[], GachaType::ActivityWeapon);
        let same = record.pity.wish;
        record.switch_schedule(2, &[], GachaType::ActivityWeapon);

        assert!(same.is_some());
        assert_eq!(record.pity.wish, None);
    }
}
