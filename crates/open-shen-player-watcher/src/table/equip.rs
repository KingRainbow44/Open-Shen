//! Weapon and artifact triggers; their refreshes read the bag or the upgrade counters.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::Weapon;
use open_shen_types::ItemId;

use super::{Cx, crossed};
use crate::api::Step;
use crate::counters::UpgradeCounters;
use crate::input::WatcherEvent;
use crate::state::{WatcherConfig, Watchers};

/// Official `WeaponUpgradeWatcher`: p0 a weapon level.
pub(super) fn weapon_upgrade(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::WeaponUpgraded { old, new, .. } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

/// Raises progress to how many times a weapon reached p0.
pub(super) fn weapon_upgrade_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let reached = counters(cx)?.weapon_levelups(config.param(0)?);
    raise_to(cx, reached)
}

/// Official `WeaponPromoteWatcher`: p0 a promote level.
pub(super) fn weapon_promote(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::WeaponPromoted { old, new } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(super) fn weapon_promote_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let reached = counters(cx)?.weapon_promote_levelups(config.param(0)?);
    raise_to(cx, reached)
}

/// Official `ReliquaryUpgradeWatcher`: p0 a level, p1 the lowest rank, p2 trace back.
pub(super) fn relic_upgrade(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::RelicUpgraded { rank, old, new } = *event else {
        return None;
    };
    let counts = rank >= config.param(1)? && crossed(old, new, config.param(0)?);
    counts.then_some(Step::Add(1))
}

/// Only with trace back: the counts of every rank from p1 up.
pub(super) fn relic_upgrade_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if !traces_back(config) {
        return None;
    }
    let reached = counters(cx)?.relic_levelups_from(config.param(1)?, config.param(0)?);
    raise_to(cx, reached)
}

/// Official `ReliquaryUpgradeEqualRankLevelWatcher`: p0 a level, p1 the rank, p2 trace back.
pub(super) fn relic_upgrade_equal_rank(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::RelicUpgraded { rank, old, new } = *event else {
        return None;
    };
    let counts = rank == config.param(1)? && crossed(old, new, config.param(0)?);
    counts.then_some(Step::Add(1))
}

pub(super) fn relic_upgrade_equal_rank_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if !traces_back(config) {
        return None;
    }
    let reached = counters(cx)?.relic_levelups(config.param(1)?, config.param(0)?);
    raise_to(cx, reached)
}

/// Official `SpecifiedWeaponUpgradeWatcher`: p0 the weapon, p1 a level.
pub(super) fn specified_weapon_upgrade(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeaponUpgraded {
        weapon_id,
        old,
        new,
    } = *event
    else {
        return None;
    };
    let counts = weapon_id.0 == config.param(0)? && crossed(old, new, config.param(1)?);
    counts.then_some(Step::Add(1))
}

/// Counts one when a held weapon of p0 is at p1.
pub(super) fn specified_weapon_upgrade_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let level = config.param(1)?;
    let held = held_weapons(cx, ItemId(config.param(0)?)).any(|weapon| weapon.level >= level);
    held.then_some(Step::Max(1))
}

/// Official `SpecifiedWeaponAwakenWatcher`: p0 the weapon, p1 a 0-based awaken level.
pub(super) fn specified_weapon_awaken(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeaponRefined {
        weapon_id,
        refinement,
    } = *event
    else {
        return None;
    };
    let counts = weapon_id.0 == config.param(0)? && refinement >= config.param(1)?;
    counts.then_some(Step::Add(1))
}

/// Counts one when a held weapon of p0 is refined to p1.
pub(super) fn specified_weapon_awaken_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let refinement = config.param(1)?;
    let held =
        held_weapons(cx, ItemId(config.param(0)?)).any(|weapon| weapon.refinement >= refinement);
    held.then_some(Step::Max(1))
}

/// Official `AnyWeaponUpgradeNumWatcher`, on every exp add, which is every upgrade here.
pub(super) fn any_weapon_upgrade(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::WeaponUpgraded { .. }).then_some(Step::Add(1))
}

/// Official `AnyRequaryUpgradeWatcher` and `AnyReliquaryUpgradeNumWatcher`, likewise.
pub(super) fn any_relic_upgrade(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::RelicUpgraded { .. }).then_some(Step::Add(1))
}

pub(super) fn counters<'w>(cx: &Cx<'w>) -> Option<&'w UpgradeCounters> {
    Some(&cx.world.get::<Watchers>(cx.player)?.counters)
}

/// Official refreshes add the difference, so progress never drops.
pub(super) fn raise_to(cx: &Cx, reached: u32) -> Option<Step> {
    (reached > cx.cur).then_some(Step::Max(reached))
}

/// Official `strToNum<bool>` reads only `1` as true; six 7.2 rows carry `2`.
fn traces_back(config: &WatcherConfig) -> bool {
    config.param(2) == Some(1)
}

/// The bag's weapons of `item_id`; trial weapons hang off their avatar, not the player.
fn held_weapons<'w>(cx: &Cx<'w>, item_id: ItemId) -> impl Iterator<Item = &'w Weapon> {
    let world = cx.world;
    world
        .get::<Children>(cx.player)
        .into_iter()
        .flat_map(|children| children.iter())
        .filter_map(move |child| world.get::<Weapon>(*child))
        .filter(move |weapon| weapon.item_id == item_id)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::PlayerEventKind;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::Guid;

    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{BLADE, Harness, OTHER_BLADE, RELIC_RANK_4, RELIC_RANK_5, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Investigation, 1);

    fn cur(harness: &Harness) -> u32 {
        harness.progress(ID).unwrap().cur
    }

    fn upgrade_weapon(harness: &mut Harness, guid: Guid, old: u32, new: u32) {
        harness.emit(PlayerEventKind::WeaponUpgraded {
            guid,
            old_level: old,
            new_level: new,
        });
    }

    fn upgrade_relic(harness: &mut Harness, guid: Guid, old: u32, new: u32) {
        harness.emit(PlayerEventKind::RelicUpgraded {
            guid,
            old_level: old,
            new_level: new,
        });
    }

    #[test]
    fn weapon_upgrade_counts_each_level_up_that_crosses_its_level() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 1, 0);
        harness.add(
            ID,
            &config(WatcherTriggerType::WeaponUpgrade, ["20", "", "", "", ""], 3),
        );

        upgrade_weapon(&mut harness, blade, 1, 19);
        upgrade_weapon(&mut harness, blade, 19, 25);
        upgrade_weapon(&mut harness, blade, 25, 30);

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn weapon_upgrade_refresh_counts_level_ups_from_before_the_add() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 1, 0);
        let other = harness.give_weapon(OTHER_BLADE, 1, 0);
        upgrade_weapon(&mut harness, blade, 1, 20);
        upgrade_weapon(&mut harness, other, 1, 40);

        harness.add(
            ID,
            &config(WatcherTriggerType::WeaponUpgrade, ["20", "", "", "", ""], 3),
        );

        assert_eq!(cur(&harness), 2);
    }

    fn promote_weapon(harness: &mut Harness, guid: Guid, promote_level: u32) {
        harness.emit(PlayerEventKind::WeaponPromoted {
            guid,
            promote_level,
        });
    }

    #[test]
    fn weapon_promote_counts_a_promotion_to_its_level() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 20, 0);
        harness.add(
            ID,
            &config(WatcherTriggerType::WeaponPromote, ["2", "", "", "", ""], 3),
        );

        promote_weapon(&mut harness, blade, 1);
        promote_weapon(&mut harness, blade, 2);

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn weapon_promote_refresh_counts_promotions_from_before_the_add() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 20, 0);
        promote_weapon(&mut harness, blade, 1);
        promote_weapon(&mut harness, blade, 2);

        harness.add(
            ID,
            &config(WatcherTriggerType::WeaponPromote, ["2", "", "", "", ""], 3),
        );

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn relic_upgrade_counts_ranks_at_least_its_lowest() {
        let mut harness = Harness::new();
        let rank_4 = harness.give_relic(RELIC_RANK_4, 1);
        let rank_5 = harness.give_relic(RELIC_RANK_5, 1);
        harness.add(
            ID,
            &config(
                WatcherTriggerType::ReliquaryUpgrade,
                ["5", "5", "1", "", ""],
                8,
            ),
        );

        upgrade_relic(&mut harness, rank_4, 1, 5);
        upgrade_relic(&mut harness, rank_5, 1, 5);

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn relic_upgrade_refresh_sums_the_ranks_only_when_it_traces_back() {
        let mut harness = Harness::new();
        let rank_4 = harness.give_relic(RELIC_RANK_4, 1);
        let rank_5 = harness.give_relic(RELIC_RANK_5, 1);
        upgrade_relic(&mut harness, rank_4, 1, 9);
        upgrade_relic(&mut harness, rank_5, 1, 9);
        let untraced = WatcherId::new(WatcherKind::Investigation, 2);

        harness.add(
            ID,
            &config(
                WatcherTriggerType::ReliquaryUpgrade,
                ["9", "1", "1", "", ""],
                8,
            ),
        );
        harness.add(
            untraced,
            &config(
                WatcherTriggerType::ReliquaryUpgrade,
                ["9", "1", "2", "", ""],
                8,
            ),
        );

        assert_eq!(cur(&harness), 2);
        assert_eq!(harness.progress(untraced).unwrap().cur, 0);
    }

    #[test]
    fn relic_upgrade_equal_rank_counts_that_rank_only() {
        let mut harness = Harness::new();
        let rank_4 = harness.give_relic(RELIC_RANK_4, 1);
        let rank_5 = harness.give_relic(RELIC_RANK_5, 1);
        upgrade_relic(&mut harness, rank_4, 1, 17);
        let watcher = config(
            WatcherTriggerType::ReliquaryUpgradeEqualRankLevel,
            ["17", "4", "1", "", ""],
            3,
        );

        harness.add(ID, &watcher);
        upgrade_relic(&mut harness, rank_5, 1, 17);

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn the_any_upgrade_kinds_count_every_upgrade_even_without_a_level_up() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 1, 0);
        let relic = harness.give_relic(RELIC_RANK_4, 1);
        let any_relic = WatcherId::new(WatcherKind::H5Activity, 2);
        let any_relic_num = WatcherId::new(WatcherKind::Reunion, 3);
        let blank = ["", "", "", "", ""];
        harness.add(
            ID,
            &config(WatcherTriggerType::AnyWeaponUpgradeNum, blank, 9),
        );
        harness.add(
            any_relic,
            &config(WatcherTriggerType::AnyReliquaryUpgrade, blank, 9),
        );
        harness.add(
            any_relic_num,
            &config(
                WatcherTriggerType::AnyReliquaryUpgradeNum,
                ["1", "", "", "", ""],
                9,
            ),
        );

        upgrade_weapon(&mut harness, blade, 1, 1);
        upgrade_weapon(&mut harness, blade, 1, 20);
        upgrade_relic(&mut harness, relic, 1, 1);

        assert_eq!(cur(&harness), 2);
        assert_eq!(harness.progress(any_relic).unwrap().cur, 1);
        assert_eq!(harness.progress(any_relic_num).unwrap().cur, 1);
    }

    #[test]
    fn specified_weapon_upgrade_counts_only_that_weapon() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 1, 0);
        let other = harness.give_weapon(OTHER_BLADE, 1, 0);
        let watcher = config(
            WatcherTriggerType::SpecifiedWeaponUpgrade,
            [&BLADE.0.to_string(), "20", "", "", ""],
            2,
        );
        harness.add(ID, &watcher);

        upgrade_weapon(&mut harness, other, 1, 20);
        upgrade_weapon(&mut harness, blade, 1, 20);

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn specified_weapon_upgrade_refresh_finds_a_held_weapon_at_the_level() {
        let mut harness = Harness::new();
        harness.give_weapon(BLADE, 40, 0);

        harness.add(
            ID,
            &config(
                WatcherTriggerType::SpecifiedWeaponUpgrade,
                [&BLADE.0.to_string(), "20", "", "", ""],
                1,
            ),
        );

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn specified_weapon_awaken_counts_a_refine_to_its_level() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 1, 0);
        let watcher = config(
            WatcherTriggerType::SpecifiedWeaponAwaken,
            [&BLADE.0.to_string(), "2", "", "", ""],
            2,
        );
        harness.add(ID, &watcher);

        harness.emit(PlayerEventKind::WeaponRefined {
            guid: blade,
            refinement: 1,
        });
        harness.emit(PlayerEventKind::WeaponRefined {
            guid: blade,
            refinement: 2,
        });

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn specified_weapon_awaken_refresh_finds_a_held_refined_weapon() {
        let mut harness = Harness::new();
        harness.give_weapon(BLADE, 1, 1);
        harness.give_weapon(BLADE, 1, 3);

        harness.add(
            ID,
            &config(
                WatcherTriggerType::SpecifiedWeaponAwaken,
                [&BLADE.0.to_string(), "2", "", "", ""],
                2,
            ),
        );

        assert_eq!(cur(&harness), 1);
    }
}
