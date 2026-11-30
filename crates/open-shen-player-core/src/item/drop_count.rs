use std::collections::{BTreeSet, HashMap};
use std::ops::Bound;

use open_shen_ecs::prelude::*;
use open_shen_resources::{NewActivityType, TypeName};
use open_shen_types::{DropId, ItemLimitType, UnixMillis};
use tracing::debug;

use crate::basic::daily::{DailyRules, last_boundary};

/// Official drop `OutputControlRecord` and `activity_output_control_record_map_`: rolls per row.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DropCounts {
    pub daily_refresh: UnixMillis,
    pub daily: HashMap<DropId, u32>,
    pub history: HashMap<DropId, u32>,
    pub activities: HashMap<TypeName<NewActivityType>, ActivityDropCounts>,
}

/// Rolls since `last_refresh`, cleared at the first roll after one of the type's schedules begins.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivityDropCounts {
    pub last_refresh: UnixMillis,
    pub counts: HashMap<DropId, u32>,
}

/// Official `activity_open_time_set_map`: each activity type's schedule begins, from the calendar.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ActivityBeginTimes(pub HashMap<TypeName<NewActivityType>, BTreeSet<UnixMillis>>);

/// Official `checkAndRecordBeforeDrop`: false, counting nothing, past a cap or off its source type.
pub(super) fn check_and_record(
    world: &mut World,
    player: Entity,
    drop: DropId,
    rolls: u32,
    limit: ItemLimitType,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.drops().drops.get(drop) else {
        return true;
    };
    if !source_admits(row.source_type, limit) {
        debug!(
            "drop {drop} refused: rolled under {limit}, its row's source is {}",
            row.source_type
        );
        return false;
    }
    let caps = row.count_limits;
    if caps.is_unlimited() {
        return true;
    }

    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let activity = data
        .try_activity()
        .and_then(|tables| tables.item_limits.activity_type(limit));
    let begins = activity.and_then(|kind| world.get_resource::<ActivityBeginTimes>()?.0.get(kind));
    let begins = begins.cloned().unwrap_or_default();

    let mut entity = world.entity_mut(player);
    let mut counts = entity.entry::<DropCounts>().or_default().into_mut();
    let counts = &mut *counts;
    if last_boundary(counts.daily_refresh, rules) != last_boundary(now, rules) {
        counts.daily.clear();
        counts.daily_refresh = now;
    }
    let activity_counts = activity.map(|kind| {
        let record = counts.activities.entry(kind.clone()).or_default();
        if began_since(&begins, record.last_refresh, now) {
            *record = ActivityDropCounts {
                last_refresh: now,
                counts: HashMap::new(),
            };
        }
        &mut record.counts
    });

    // Official doubles the daily and activity caps, never the history one.
    let twice = |cap: Option<u32>| cap.map(|cap| cap.saturating_mul(2));
    let past = limit != ItemLimitType::GM
        && (passes(&counts.daily, drop, rolls, twice(caps.everyday))
            || passes(&counts.history, drop, rolls, caps.history)
            || activity_counts
                .as_deref()
                .is_some_and(|held| passes(held, drop, rolls, twice(caps.activity))));
    if past {
        debug!("drop {drop} refused: {rolls} more rolls pass its row's counts");
        return false;
    }

    add(&mut counts.daily, drop, rolls);
    add(&mut counts.history, drop, rolls);
    if let Some(held) = activity_counts {
        add(held, drop, rolls);
    }

    true
}

/// Official `internalCheckOutputControl`'s type match, but a roll under none passes (unported).
fn source_admits(source: ItemLimitType, limit: ItemLimitType) -> bool {
    [ItemLimitType::NONE, ItemLimitType::GM, source].contains(&limit)
        || source == ItemLimitType::NONE
}

/// Official `isCrossActivityBeginTime`: the first begin after `last` has been reached.
fn began_since(begins: &BTreeSet<UnixMillis>, last: UnixMillis, now: UnixMillis) -> bool {
    let mut later = begins.range((Bound::Excluded(last), Bound::Unbounded));
    later.next().is_some_and(|&begin| now >= begin)
}

fn passes(held: &HashMap<DropId, u32>, drop: DropId, rolls: u32, cap: Option<u32>) -> bool {
    let Some(cap) = cap else {
        return false;
    };
    let held = held.get(&drop).copied().unwrap_or(0);
    held.checked_add(rolls).is_none_or(|total| total > cap)
}

fn add(held: &mut HashMap<DropId, u32>, drop: DropId, rolls: u32) {
    let count = held.entry(drop).or_default();
    *count = count.saturating_add(rolls);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_resources::{ActivityItemLimits, ActivityTables, ResourcePack};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::basic::testing::{
        ACTIVITY_DROP, EVERYDAY_DROP, HISTORY_DROP, Harness, LOOT_CHEST_DROP, NOW, SOURCED_DROP,
        SOURCED_DROP_LIMIT, test_pack,
    };
    use crate::item::{RollError, roll_drop};

    const DAY: Duration = Duration::from_secs(86_400);
    /// Winter camp's 3.4 drop limit type, as its snow drifts roll under.
    const CAMP_LIMIT: ItemLimitType = ItemLimitType(2302);
    const CAMP: TypeName<NewActivityType> = TypeName::Known(NewActivityType::WinterCamp);

    fn pack() -> ResourcePack {
        let mut pack = test_pack();
        pack.set_activity(ActivityTables {
            item_limits: ActivityItemLimits {
                drops: [(CAMP, CAMP_LIMIT)].into(),
                ..ActivityItemLimits::default()
            },
            ..ActivityTables::default()
        });
        pack
    }

    fn harness() -> Harness {
        Harness::restored_on(pack(), &Default::default(), NOW, true)
    }

    /// The items rolled, `None` when the row's counts refuse the roll.
    fn roll(harness: &mut Harness, drop: DropId, rolls: u32, limit: ItemLimitType) -> Option<u32> {
        let player = harness.player;
        match roll_drop(&mut harness.world, player, drop, rolls, 1, limit) {
            Ok(rolled) => Some(rolled.iter().map(|line: &ItemCount| line.count).sum()),
            Err(RollError::Refused(refused)) if refused == drop => None,
            Err(error) => panic!("{error}"),
        }
    }

    fn begins(harness: &mut Harness, times: &[UnixMillis]) {
        let times = times.iter().copied().collect();
        let begins = ActivityBeginTimes([(CAMP, times)].into());
        harness.world.insert_resource(begins);
    }

    #[test]
    fn an_everyday_limit_forbids_only_rolls_past_twice_it_and_starts_again_after_the_reset() {
        let mut harness = harness();
        let none = ItemLimitType::NONE;

        assert_eq!(roll(&mut harness, EVERYDAY_DROP, 1, none), Some(1));
        assert_eq!(roll(&mut harness, EVERYDAY_DROP, 2, none), None);
        assert_eq!(roll(&mut harness, EVERYDAY_DROP, 1, none), Some(1));
        assert_eq!(roll(&mut harness, EVERYDAY_DROP, 1, none), None);
        harness.set_now(NOW.saturating_add(DAY));

        assert_eq!(roll(&mut harness, EVERYDAY_DROP, 2, none), Some(2));
        let counts = harness.world.get::<DropCounts>(harness.player).unwrap();
        assert_eq!(counts.daily[&EVERYDAY_DROP], 2);
        assert_eq!(counts.history[&EVERYDAY_DROP], 4);
    }

    #[test]
    fn a_history_limit_forbids_past_once_it_and_never_starts_again() {
        let mut harness = harness();
        let none = ItemLimitType::NONE;

        assert_eq!(roll(&mut harness, HISTORY_DROP, 3, none), None);
        assert_eq!(roll(&mut harness, HISTORY_DROP, 2, none), Some(2));
        harness.set_now(NOW.saturating_add(DAY * 400));

        assert_eq!(roll(&mut harness, HISTORY_DROP, 1, none), None);
    }

    #[test]
    fn an_activity_limit_counts_per_activity_type_and_starts_again_when_a_schedule_begins() {
        let mut harness = harness();
        let later = NOW.saturating_add(DAY * 30);
        begins(&mut harness, &[NOW, later]);

        assert_eq!(roll(&mut harness, ACTIVITY_DROP, 2, CAMP_LIMIT), Some(2));
        assert_eq!(roll(&mut harness, ACTIVITY_DROP, 1, CAMP_LIMIT), None);
        harness.set_now(later.saturating_sub(Duration::from_secs(1)));
        assert_eq!(roll(&mut harness, ACTIVITY_DROP, 1, CAMP_LIMIT), None);
        harness.set_now(later);

        assert_eq!(roll(&mut harness, ACTIVITY_DROP, 2, CAMP_LIMIT), Some(2));
    }

    #[test]
    fn an_activity_limit_caps_nothing_under_a_limit_type_no_activity_names() {
        let mut harness = harness();
        let none = ItemLimitType::NONE;

        assert_eq!(roll(&mut harness, ACTIVITY_DROP, 5, none), Some(5));
        assert_eq!(roll(&mut harness, ACTIVITY_DROP, 5, none), Some(5));

        let counts = harness.world.get::<DropCounts>(harness.player).unwrap();
        assert!(counts.activities.is_empty());
    }

    #[test]
    fn a_gm_roll_skips_the_check_but_counts_and_an_unlimited_row_neither_checks_nor_counts() {
        let mut harness = harness();
        let (gm, none) = (ItemLimitType::GM, ItemLimitType::NONE);

        assert_eq!(roll(&mut harness, HISTORY_DROP, 3, gm), Some(3));
        assert_eq!(roll(&mut harness, HISTORY_DROP, 1, none), None);
        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 5, none), Some(10));

        let counts = harness.world.get::<DropCounts>(harness.player).unwrap();
        assert_eq!(counts.history, [(HISTORY_DROP, 3)].into());
        assert!(!counts.daily.contains_key(&LOOT_CHEST_DROP));
    }

    #[test]
    fn a_roll_under_another_limit_type_than_its_row_s_source_type_is_refused() {
        let mut harness = harness();
        let monster = ItemLimitType::MONSTER_EXCEL_DROP;

        assert_eq!(roll(&mut harness, SOURCED_DROP, 1, monster), None);
        assert_eq!(
            roll(&mut harness, SOURCED_DROP, 1, SOURCED_DROP_LIMIT),
            Some(1)
        );
        assert_eq!(
            roll(&mut harness, SOURCED_DROP, 1, ItemLimitType::GM),
            Some(1)
        );
        assert_eq!(
            roll(&mut harness, SOURCED_DROP, 1, ItemLimitType::NONE),
            Some(1)
        );
        assert_eq!(roll(&mut harness, EVERYDAY_DROP, 1, monster), Some(1));
    }

    #[test]
    fn the_drop_counts_survive_a_save() {
        let mut harness = harness();
        begins(&mut harness, &[NOW]);
        roll(&mut harness, EVERYDAY_DROP, 1, ItemLimitType::NONE);
        roll(&mut harness, ACTIVITY_DROP, 1, CAMP_LIMIT);
        let counts = harness.world.get::<DropCounts>(harness.player).cloned();

        let restored = Harness::restored_on(pack(), &harness.snapshot(), NOW, false);

        let reloaded = restored.world.get::<DropCounts>(restored.player).cloned();
        assert_eq!(reloaded, counts);
        assert!(counts.is_some_and(|counts| counts.activities[&CAMP].counts.len() == 1));
    }
}
