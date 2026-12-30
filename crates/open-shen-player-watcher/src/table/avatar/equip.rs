//! Weapon and artifact triggers, whose refreshes read the bag or the upgrade counters.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::equip::EquipChange;
use open_shen_player_core::item::{Reliquary, Weapon, gun_accessory_counts};
use open_shen_resources::ResourcePack;
use open_shen_types::ItemId;

use super::count_avatars;
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::counters::UpgradeCounters;
use crate::state::{WatcherConfig, Watchers};
use crate::table::{Cx, crossed};

/// P0 a weapon level.
pub(in crate::table) fn weapon_upgrade(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeaponUpgraded { old, new, .. } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

/// Raises progress to how many times a weapon reached p0.
pub(in crate::table) fn weapon_upgrade_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let reached = counters(cx)?.weapon_levelups(config.param(0)?);
    raise_to(cx, reached)
}

/// P0 a promote level.
pub(in crate::table) fn weapon_promote(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeaponPromoted { old, new } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(in crate::table) fn weapon_promote_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let reached = counters(cx)?.weapon_promote_levelups(config.param(0)?);
    raise_to(cx, reached)
}

/// P0 a level, p1 the lowest rank, p2 trace back.
pub(in crate::table) fn relic_upgrade(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::RelicUpgraded { rank, old, new } = *event else {
        return None;
    };
    let counts = rank >= config.param(1)? && crossed(old, new, config.param(0)?);

    counts.then_some(Step::Add(1))
}

/// Only with trace back: the counts of every rank from p1 up.
pub(in crate::table) fn relic_upgrade_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if !traces_back(config) {
        return None;
    }
    let reached = counters(cx)?.relic_levelups_from(config.param(1)?, config.param(0)?);

    raise_to(cx, reached)
}

/// P0 a level, p1 the rank, p2 trace back.
pub(in crate::table) fn relic_upgrade_equal_rank(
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

pub(in crate::table) fn relic_upgrade_equal_rank_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    if !traces_back(config) {
        return None;
    }
    let reached = counters(cx)?.relic_levelups(config.param(1)?, config.param(0)?);

    raise_to(cx, reached)
}

/// P0 the weapon, p1 a level.
pub(in crate::table) fn specified_weapon_upgrade(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeaponUpgraded { weapon_id, old, new } = *event else {
        return None;
    };
    let counts = weapon_id.0 == config.param(0)? && crossed(old, new, config.param(1)?);

    counts.then_some(Step::Add(1))
}

/// Counts one when a held weapon of p0 is at p1.
pub(in crate::table) fn specified_weapon_upgrade_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    let level = config.param(1)?;
    let held = held_weapons(cx, ItemId(config.param(0)?)).any(|weapon| weapon.level >= level);

    held.then_some(Step::Max(1))
}

/// P0 the weapon, p1 a 0-based awaken level.
pub(in crate::table) fn specified_weapon_awaken(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeaponRefined { weapon_id, refinement } = *event else {
        return None;
    };
    let counts = weapon_id.0 == config.param(0)? && refinement >= config.param(1)?;

    counts.then_some(Step::Add(1))
}

/// Counts one when a held weapon of p0 is refined to p1.
pub(in crate::table) fn specified_weapon_awaken_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    let refinement = config.param(1)?;
    let held =
        held_weapons(cx, ItemId(config.param(0)?)).any(|weapon| weapon.refinement >= refinement);

    held.then_some(Step::Max(1))
}

/// Runs on every exp add, which is every upgrade here.
pub(in crate::table) fn any_weapon_upgrade(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    matches!(event, WatcherEvent::WeaponUpgraded { .. }).then_some(Step::Add(1))
}

/// Adds one per relic upgrade.
pub(in crate::table) fn any_relic_upgrade(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    matches!(event, WatcherEvent::RelicUpgraded { .. }).then_some(Step::Add(1))
}

/// Recovered, assumed pending the maintainer: p0 the lowest rank, each level gained adds one.
pub(in crate::table) fn any_rank_level_relic_upgrade(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::RelicUpgraded { rank, old, new } = *event else {
        return None;
    };
    let gained = new.saturating_sub(old);

    (rank >= config.param(0)? && gained > 0).then_some(Step::Add(gained))
}

/// Recovered, assumed: no params, each level any weapon gains adds one.
pub(in crate::table) fn any_weapon_upgrade_level(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeaponUpgraded { old, new, .. } = *event else {
        return None;
    };
    let gained = new.saturating_sub(old);

    (gained > 0).then_some(Step::Add(gained))
}

/// P0 the artifacts one avatar wears.
pub(in crate::table) fn wear_reliquary(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::RelicChanged { change, relics, .. } = event else {
        return None;
    };

    let wanted = config.param(0)?;
    let worn = u32::try_from(relics.len()).ok()?;

    match change {
        EquipChange::Worn => (worn == wanted).then_some(Step::Add(1)),
        EquipChange::TakenOff => (worn + 1 == wanted).then_some(Step::Sub(1)),
    }
}

/// Corrects progress to the formal avatars wearing p0 artifacts or more.
pub(in crate::table) fn wear_reliquary_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let wanted = usize::try_from(config.param(0)?).ok()?;
    let count = count_avatars(cx, |avatar, _| {
        avatar_relics(cx.world, avatar).len() >= wanted
    });

    Some(Step::Set(count))
}

/// P0 the lowest rank, p1 the same-set count.
pub(in crate::table) fn reliquary_set_num(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::RelicChanged { item_id, change, relics } = event else {
        return None;
    };

    let rule = SetRule::of(config)?;
    let data = &cx.world.resource::<GameData>().0;

    let mut before = relics.clone();
    match change {
        EquipChange::Worn => before.retain(|relic| relic != item_id),
        EquipChange::TakenOff => before.push(*item_id),
    }

    match (rule.holds(data, &before), rule.holds(data, relics)) {
        (false, true) => Some(Step::Add(1)),
        (true, false) => Some(Step::Sub(1)),
        _ => None,
    }
}

pub(in crate::table) fn reliquary_set_num_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let rule = SetRule::of(config)?;
    let data = &cx.world.resource::<GameData>().0;
    let count = count_avatars(cx, |avatar, _| {
        rule.holds(data, &avatar_relics(cx.world, avatar))
    });

    Some(Step::Set(count))
}

struct SetRule {
    min_rank: u32,
    same_set: u32,
}

impl SetRule {
    /// The 7.2 rows leave the same-set count empty and read "4-piece set".
    const DEFAULT_SAME_SET: u32 = 4;

    fn of(config: &WatcherConfig) -> Option<Self> {
        Some(Self {
            min_rank: config.param(0)?,
            same_set: config.param(1).unwrap_or(Self::DEFAULT_SAME_SET),
        })
    }

    /// Set 0 counts as a set like any other.
    fn holds(&self, data: &ResourcePack, relics: &[ItemId]) -> bool {
        let mut sets: BTreeMap<u32, u32> = BTreeMap::new();
        for relic in relics {
            let Some(row) = data.item().reliquaries.get(*relic) else {
                continue;
            };
            if row.rank_level >= self.min_rank {
                *sets.entry(row.set_id).or_default() += 1;
            }
        }

        sets.values().any(|count| *count >= self.same_set)
    }
}

fn avatar_relics(world: &World, avatar: Entity) -> Vec<ItemId> {
    world
        .get::<Equipment>(avatar)
        .map_or_else(Vec::new, |equipment| worn_relics(world, equipment))
}

pub(crate) fn worn_relics(world: &World, equipment: &Equipment) -> Vec<ItemId> {
    equipment
        .relics
        .iter()
        .flatten()
        .filter_map(|relic| world.get::<Reliquary>(*relic))
        .map(|relic| relic.item_id)
        .collect()
}

pub(in crate::table) fn counters<'w>(cx: &Cx<'w>) -> Option<&'w UpgradeCounters> {
    Some(&cx.world.get::<Watchers>(cx.player)?.counters)
}

/// A refresh adds the difference, so progress never drops.
pub(in crate::table) fn raise_to(cx: &Cx, reached: u32) -> Option<Step> {
    (reached > cx.cur).then_some(Step::Max(reached))
}

/// Only `1` reads as true, six 7.2 rows carry `2`.
fn traces_back(config: &WatcherConfig) -> bool {
    config.param(2) == Some(1)
}

/// The bag's weapons of `item_id`.
///
/// Trial weapons hang off their avatar, not the player.
fn held_weapons<'w>(cx: &Cx<'w>, item_id: ItemId) -> impl Iterator<Item = &'w Weapon> {
    let world = cx.world;
    world
        .get::<Children>(cx.player)
        .into_iter()
        .flat_map(|children| children.iter())
        .filter_map(move |child| world.get::<Weapon>(*child))
        .filter(move |weapon| weapon.item_id == item_id)
}

/// P0 how many accessories one gun has, whichever gun.
pub(in crate::table) fn any_gun_accessories(
    cx: &Cx,
    config: &WatcherConfig,
    _: &WatcherEvent,
) -> Option<Step> {
    any_gun_accessories_refresh(cx, config)
}

pub(in crate::table) fn any_gun_accessories_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    let wanted = config.param(0)?;
    let counts = gun_accessory_counts(cx.world, cx.player);

    counts
        .iter()
        .any(|(_, count)| *count >= wanted as usize)
        .then_some(Step::Max(1))
}

/// P0 `"224001:4,224002:4"`, every gun with its number of accessories.
pub(in crate::table) fn listed_gun_accessories(
    cx: &Cx,
    config: &WatcherConfig,
    _: &WatcherEvent,
) -> Option<Step> {
    listed_gun_accessories_refresh(cx, config)
}

pub(in crate::table) fn listed_gun_accessories_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    let counts = gun_accessory_counts(cx.world, cx.player);
    let is_held = |pair: &str| {
        let (gun, wanted) = pair.split_once(':')?;
        let (gun, wanted) = (ItemId(gun.parse().ok()?), wanted.parse::<usize>().ok()?);
        let mut held = counts.iter().filter(|(item_id, _)| *item_id == gun);

        held.any(|(_, count)| *count >= wanted).then_some(())
    };
    config.params[0].split(',').try_for_each(is_held)?;

    Some(Step::Max(1))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_player_core::equip::EquipSlot;
    use open_shen_player_core::event::PlayerEventKind;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{AvatarId, Guid, ItemId};

    use crate::state::{WatcherConfig, WatcherId, WatcherKind};
    use crate::testing::{
        BLADE, BOWMAN, Harness, OTHER_BLADE, OTHER_SET_CIRCLET, RELIC_RANK_4, RELIC_RANK_5,
        SET_RELICS, SWORDSMAN, config,
    };

    const ID: WatcherId = WatcherId::new(WatcherKind::Investigation, 1);

    fn cur(harness: &Harness) -> u32 {
        harness.progress(ID).unwrap().cur
    }

    fn upgrade_weapon(harness: &mut Harness, guid: Guid, old: u32, new: u32) {
        harness.emit(PlayerEventKind::WeaponUpgraded { guid, old_level: old, new_level: new });
    }

    fn upgrade_relic(harness: &mut Harness, guid: Guid, old: u32, new: u32) {
        harness.emit(PlayerEventKind::RelicUpgraded { guid, old_level: old, new_level: new });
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
        harness.emit(PlayerEventKind::WeaponPromoted { guid, promote_level });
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
    fn any_weapon_upgrade_level_adds_every_level_any_weapon_gains() {
        let mut harness = Harness::new();
        let blade = harness.give_weapon(BLADE, 1, 0);
        let other = harness.give_weapon(OTHER_BLADE, 20, 0);
        let watcher = config(
            WatcherTriggerType::AnyWeaponUpgradeLevel,
            ["", "", "", "", ""],
            20,
        );
        harness.add(ID, &watcher);

        upgrade_weapon(&mut harness, blade, 1, 4);
        upgrade_weapon(&mut harness, other, 20, 22);
        upgrade_weapon(&mut harness, blade, 4, 4);

        assert_eq!(cur(&harness), 5);
    }

    #[test]
    fn any_rank_level_relic_upgrade_adds_the_levels_of_its_rank_and_above() {
        let mut harness = Harness::new();
        let rank_4 = harness.give_relic(RELIC_RANK_4, 1);
        let rank_5 = harness.give_relic(RELIC_RANK_5, 1);
        let watcher = config(
            WatcherTriggerType::AnyRankLevelReliquaryUpgradeLevel,
            ["5", "", "", "", ""],
            30,
        );
        harness.add(ID, &watcher);

        upgrade_relic(&mut harness, rank_4, 1, 5);
        upgrade_relic(&mut harness, rank_5, 1, 5);
        upgrade_relic(&mut harness, rank_5, 5, 6);

        assert_eq!(cur(&harness), 5);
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

        harness.emit(PlayerEventKind::WeaponRefined { guid: blade, refinement: 1 });
        harness.emit(PlayerEventKind::WeaponRefined { guid: blade, refinement: 2 });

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

    const ICE_GUN: ItemId = ItemId(224_001);
    const LAUNCHER: ItemId = ItemId(224_003);

    #[test]
    fn an_accessory_counts_for_the_gun_it_is_on() {
        const ANY: WatcherId = WatcherId::new(WatcherKind::Achievement, 2);
        const BOTH: WatcherId = WatcherId::new(WatcherKind::Achievement, 3);

        let mut harness = Harness::new();
        harness.give_gun(ICE_GUN, 1);
        harness.give_gun(LAUNCHER, 2);
        let any = WatcherTriggerType::AnyTpsWeaponAccessoryNumReach;
        let listed = WatcherTriggerType::TpsWeaponAccessoryNumReach;
        harness.add(ID, &config(any, ["2", "", "", "", ""], 1));
        harness.add(ANY, &config(any, ["3", "", "", "", ""], 1));
        harness.add(
            BOTH,
            &config(listed, ["224001:1,224003:3", "", "", "", ""], 1),
        );
        let progress =
            |harness: &Harness| [ID, ANY, BOTH].map(|id| harness.progress(id).unwrap().cur);
        assert_eq!(progress(&harness), [1, 0, 0]);

        harness.unlock_gun_accessory(ICE_GUN);
        assert_eq!(progress(&harness), [1, 0, 0]);
        harness.unlock_gun_accessory(LAUNCHER);
        assert_eq!(progress(&harness), [1, 1, 1]);
    }

    fn armed(relics: &[ItemId]) -> (Harness, Vec<Guid>) {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        let guids = relics
            .iter()
            .map(|relic| harness.grant_relic(*relic))
            .collect();

        (harness, guids)
    }

    fn wear_all(harness: &mut Harness, avatar: AvatarId, guids: &[Guid]) {
        for guid in guids {
            harness.wear(avatar, *guid);
        }
    }

    fn wear_reliquary() -> WatcherConfig {
        config(WatcherTriggerType::WearReliquary, ["4", "", "", "", ""], 1)
    }

    #[test]
    fn wear_reliquary_adds_at_the_count_and_takes_back_below_it() {
        let (mut harness, guids) = armed(&SET_RELICS);
        harness.add(ID, &wear_reliquary());

        wear_all(&mut harness, BOWMAN, &guids[..3]);
        assert_eq!(cur(&harness), 0);
        harness.wear(BOWMAN, guids[3]);
        assert_eq!(cur(&harness), 1);
        harness.wear(BOWMAN, guids[4]);
        harness.take_off(BOWMAN, EquipSlot::Bracer);
        assert_eq!(cur(&harness), 1);
        harness.take_off(BOWMAN, EquipSlot::Necklace);
        assert_eq!(cur(&harness), 0);
    }

    #[test]
    fn wear_reliquary_follows_a_swap_between_two_avatars() {
        let (mut harness, guids) = armed(&[SET_RELICS, SET_RELICS].concat());
        harness.obtain_avatar(SWORDSMAN);
        wear_all(&mut harness, BOWMAN, &guids[..4]);
        wear_all(&mut harness, SWORDSMAN, &guids[5..8]);
        harness.add(
            ID,
            &config(WatcherTriggerType::WearReliquary, ["4", "", "", "", ""], 2),
        );
        assert_eq!(cur(&harness), 1);

        harness.wear(SWORDSMAN, guids[3]);

        assert_eq!(cur(&harness), 1);
        let ring = harness
            .world
            .get::<Equipment>(harness.avatar(SWORDSMAN))
            .unwrap()
            .relics[3];
        assert!(ring.is_some());
    }

    #[test]
    fn wear_reliquary_refresh_counts_avatars_wearing_enough() {
        let (mut harness, guids) = armed(&SET_RELICS);
        wear_all(&mut harness, BOWMAN, &guids[..4]);

        harness.add(ID, &wear_reliquary());

        assert_eq!(cur(&harness), 1);
    }

    fn set_num(rank: &str) -> WatcherConfig {
        config(
            WatcherTriggerType::ReliquarySetNum,
            [rank, "", "", "", ""],
            2,
        )
    }

    #[test]
    fn reliquary_set_num_counts_an_avatar_reaching_four_of_one_set() {
        let (mut harness, guids) = armed(&SET_RELICS);
        let other = harness.grant_relic(OTHER_SET_CIRCLET);
        harness.add(ID, &set_num("4"));

        wear_all(&mut harness, BOWMAN, &guids[..3]);
        harness.wear(BOWMAN, other);
        assert_eq!(cur(&harness), 0);
        harness.wear(BOWMAN, guids[4]);
        assert_eq!(cur(&harness), 1);
        harness.wear(BOWMAN, guids[3]);
        harness.take_off(BOWMAN, EquipSlot::Bracer);
        assert_eq!(cur(&harness), 1);
        harness.wear(BOWMAN, other);
        assert_eq!(cur(&harness), 0);
    }

    #[test]
    fn reliquary_set_num_skips_artifacts_below_its_rank() {
        let (mut harness, guids) = armed(&SET_RELICS);
        harness.add(ID, &set_num("5"));

        wear_all(&mut harness, BOWMAN, &guids);

        assert_eq!(cur(&harness), 0);
    }

    #[test]
    fn reliquary_set_num_reads_its_same_set_count_when_given() {
        let (mut harness, guids) = armed(&SET_RELICS);
        let two_piece = config(
            WatcherTriggerType::ReliquarySetNum,
            ["4", "2", "", "", ""],
            1,
        );
        harness.add(ID, &two_piece);

        wear_all(&mut harness, BOWMAN, &guids[..2]);

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn reliquary_set_num_refresh_counts_avatars_with_the_set() {
        let (mut harness, guids) = armed(&SET_RELICS);
        wear_all(&mut harness, BOWMAN, &guids[..4]);

        harness.add(ID, &set_num("4"));

        assert_eq!(cur(&harness), 1);
    }
}
