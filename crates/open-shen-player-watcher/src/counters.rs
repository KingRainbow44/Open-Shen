//! Official `PlayerItemComp`'s level-up and `PlayerSceneComp`'s interact counts, for refreshes.

use std::collections::BTreeMap;

/// Official `addWeaponLevelupNum` drops a level past this.
const MAX_WEAPON_LEVEL: u32 = 100;
/// Official `addWeaponPromoteLevelupNum` drops a promote level past this.
const MAX_WEAPON_PROMOTE_LEVEL: u32 = 10;
/// Official `addReliquaryLevelupNum` drops a rank past this.
const MAX_RELIC_RANK: u32 = 10;
/// Official `addReliquaryLevelupNum` drops a level past this.
const MAX_RELIC_LEVEL: u32 = 100;

/// Level to how many times one of the player's items reached it.
pub(crate) type LevelCounts = BTreeMap<u32, u32>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct UpgradeCounters {
    pub(crate) weapon_levels: LevelCounts,
    pub(crate) weapon_promote_levels: LevelCounts,
    /// Artifact rank to its level counts.
    pub(crate) relic_levels: BTreeMap<u32, LevelCounts>,
    /// Gadget id to its finished interacts, official `gadget_interact_num_map_`.
    pub(crate) gadget_interacts: BTreeMap<u32, u32>,
}

impl UpgradeCounters {
    pub(crate) fn add_weapon_levels(&mut self, old: u32, new: u32) {
        if new <= MAX_WEAPON_LEVEL {
            count_passed(&mut self.weapon_levels, old, new);
        }
    }

    pub(crate) fn add_weapon_promote_levels(&mut self, old: u32, new: u32) {
        if new <= MAX_WEAPON_PROMOTE_LEVEL {
            count_passed(&mut self.weapon_promote_levels, old, new);
        }
    }

    pub(crate) fn add_relic_levels(&mut self, rank: u32, old: u32, new: u32) {
        if rank <= MAX_RELIC_RANK && new <= MAX_RELIC_LEVEL && old < new {
            count_passed(self.relic_levels.entry(rank).or_default(), old, new);
        }
    }

    pub(crate) fn add_gadget_interact(&mut self, gadget_id: u32) {
        let count = self.gadget_interacts.entry(gadget_id).or_default();
        *count = count.saturating_add(1);
    }

    pub(crate) fn gadget_interacts(&self, gadget_id: u32) -> u32 {
        self.gadget_interacts.get(&gadget_id).copied().unwrap_or(0)
    }

    pub(crate) fn weapon_levelups(&self, level: u32) -> u32 {
        self.weapon_levels.get(&level).copied().unwrap_or(0)
    }

    pub(crate) fn weapon_promote_levelups(&self, promote_level: u32) -> u32 {
        self.weapon_promote_levels
            .get(&promote_level)
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn relic_levelups(&self, rank: u32, level: u32) -> u32 {
        self.relic_levels
            .get(&rank)
            .and_then(|counts| counts.get(&level))
            .copied()
            .unwrap_or(0)
    }

    /// Every rank from `lowest` up; official walks to the highest rank, none above has counts.
    pub(crate) fn relic_levelups_from(&self, lowest: u32, level: u32) -> u32 {
        self.relic_levels
            .range(lowest..)
            .filter_map(|(_, counts)| counts.get(&level))
            .fold(0, |sum, count| sum.saturating_add(*count))
    }
}

/// Adds one to each level in `old + 1..=new`.
fn count_passed(counts: &mut LevelCounts, old: u32, new: u32) {
    for level in old.saturating_add(1)..=new {
        let count = counts.entry(level).or_default();
        *count = count.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weapon_level_change_counts_every_level_it_passed() {
        let mut counters = UpgradeCounters::default();

        counters.add_weapon_levels(1, 20);
        counters.add_weapon_levels(15, 40);

        assert_eq!(counters.weapon_levelups(1), 0);
        assert_eq!(counters.weapon_levelups(2), 1);
        assert_eq!(counters.weapon_levelups(20), 2);
        assert_eq!(counters.weapon_levelups(40), 1);
        assert_eq!(counters.weapon_levelups(41), 0);
    }

    #[test]
    fn a_level_past_the_official_cap_counts_nothing() {
        let mut counters = UpgradeCounters::default();

        counters.add_weapon_levels(90, 101);
        counters.add_weapon_promote_levels(5, 11);
        counters.add_relic_levels(11, 1, 5);
        counters.add_relic_levels(5, 90, 101);

        assert_eq!(counters, UpgradeCounters::default());
    }

    #[test]
    fn a_promotion_counts_each_promote_level_it_passed() {
        let mut counters = UpgradeCounters::default();

        counters.add_weapon_promote_levels(1, 3);

        assert_eq!(counters.weapon_promote_levelups(1), 0);
        assert_eq!(counters.weapon_promote_levelups(2), 1);
        assert_eq!(counters.weapon_promote_levelups(3), 1);
    }

    #[test]
    fn artifact_levels_count_by_rank() {
        let mut counters = UpgradeCounters::default();

        counters.add_relic_levels(4, 1, 9);
        counters.add_relic_levels(5, 1, 5);

        assert_eq!(counters.relic_levelups(4, 9), 1);
        assert_eq!(counters.relic_levelups(5, 9), 0);
        assert_eq!(counters.relic_levelups(5, 5), 1);
        assert_eq!(counters.relic_levelups(3, 5), 0);
    }

    #[test]
    fn artifact_levels_sum_over_every_rank_from_the_lowest() {
        let mut counters = UpgradeCounters::default();

        counters.add_relic_levels(3, 1, 5);
        counters.add_relic_levels(4, 1, 5);
        counters.add_relic_levels(5, 1, 5);

        assert_eq!(counters.relic_levelups_from(4, 5), 2);
        assert_eq!(counters.relic_levelups_from(0, 5), 3);
    }
}
