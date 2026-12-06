use std::collections::{BTreeSet, HashMap};
use std::fmt::Display;
use std::hash::Hash;
use std::ops::Bound;

use open_shen_ecs::prelude::*;
use open_shen_resources::{DropCountLimits, NewActivityType, ResourcePack, TypeName, reward};
use open_shen_types::{DropId, ItemLimitType, RewardId, UnixMillis};
use tracing::debug;

use crate::basic::daily::{DailyRules, last_boundary};

/// Official `OutputControlRecord` and its activity records: outputs per key since each refresh.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct OutputCounts<K: Hash + Eq + Send + Sync + 'static> {
    pub daily_refresh: UnixMillis,
    pub daily: HashMap<K, u32>,
    pub history: HashMap<K, u32>,
    pub activities: HashMap<TypeName<NewActivityType>, ActivityCounts<K>>,
}

impl<K: Hash + Eq + Send + Sync + 'static> Default for OutputCounts<K> {
    fn default() -> Self {
        Self {
            daily_refresh: UnixMillis::default(),
            daily: HashMap::new(),
            history: HashMap::new(),
            activities: HashMap::new(),
        }
    }
}

/// Rolls per drop row, official `output_control_record_map_[OUTPUT_CONTROL_DROP]`.
pub type DropCounts = OutputCounts<DropId>;

/// Outputs per limit type, official `output_control_record_map_[OUTPUT_CONTROL_NONE]`.
pub type LimitTypeCounts = OutputCounts<ItemLimitType>;

/// Grants per reward row, official `output_control_record_map_[OUTPUT_CONTROL_REWARD]`.
pub type RewardCounts = OutputCounts<RewardId>;

/// Counts since `last_refresh`, cleared at the first count after one of the type's schedules begins.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityCounts<K: Hash + Eq> {
    pub last_refresh: UnixMillis,
    pub counts: HashMap<K, u32>,
}

impl<K: Hash + Eq> Default for ActivityCounts<K> {
    fn default() -> Self {
        Self {
            last_refresh: UnixMillis::default(),
            counts: HashMap::new(),
        }
    }
}

pub type ActivityDropCounts = ActivityCounts<DropId>;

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
    let control = Control {
        kind: "drop",
        source: row.source_type,
        caps: row.count_limits,
    };

    check_and_record_output(world, player, drop, rolls, limit, control)
}

/// Official `checkAndRecordBeforeReward` for one reward: false, counting nothing, when refused.
pub fn check_and_record_reward(
    world: &mut World,
    player: Entity,
    reward: RewardId,
    limit: ItemLimitType,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let drops = data.drops();
    if drops.rewards.get(reward).is_none() {
        debug!("reward {reward} has no row");
        return !output_control_forbids(&data);
    }
    let row = drops
        .reward_controls
        .get(reward)
        .copied()
        .unwrap_or_default();
    let control = Control {
        kind: "reward",
        source: row.source_type,
        caps: row.count_limits,
    };

    check_and_record_output(world, player, reward, 1, limit, control)
}

/// Official `addExcelMailAndTryAttachRewardWhenAvailable`'s check of a template's row reward.
pub fn check_and_record_mail_reward(
    world: &mut World,
    player: Entity,
    config_id: u32,
    limit: ItemLimitType,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let row = data.drops().mails.get(config_id);
    let reward = row.map_or(RewardId(0), |row| row.reward_id);
    if reward == RewardId(0) {
        return true;
    }

    check_and_record_reward(world, player, reward, limit) && reward::items(&data, reward).is_ok()
}

/// A drop or reward row's source type and count caps.
#[derive(Clone, Copy)]
struct Control {
    kind: &'static str,
    source: ItemLimitType,
    caps: DropCountLimits,
}

/// Official `internalCheckBeforeDrop` or `internalCheckBeforeReward`, then the records.
fn check_and_record_output<K>(
    world: &mut World,
    player: Entity,
    key: K,
    rolls: u32,
    limit: ItemLimitType,
    control: Control,
) -> bool
where
    K: Hash + Eq + Copy + Display + Send + Sync + 'static,
{
    let data = world.resource::<GameData>().0.clone();
    let type_caps = limit_type_caps(&data, limit);
    if let Some(reason) = refusal(world, player, key, rolls, limit, control, type_caps) {
        if output_control_forbids(&data) {
            debug!("{} {key} refused: {reason}", control.kind);
            return false;
        }
        debug!("{} {key} kept, output control off: {reason}", control.kind);
    }

    if type_caps.is_some() {
        with_counts(
            world,
            player,
            limit,
            |counts: &mut LimitTypeCounts, activity| {
                add_all(counts, activity, limit, 1);
            },
        );
    }
    if !control.caps.is_unlimited() {
        with_counts(
            world,
            player,
            limit,
            |counts: &mut OutputCounts<K>, activity| {
                add_all(counts, activity, key, rolls);
            },
        );
    }

    true
}

/// Why the limit type's count, the row's source type or the row's counts refuse the output.
fn refusal<K>(
    world: &mut World,
    player: Entity,
    key: K,
    rolls: u32,
    limit: ItemLimitType,
    control: Control,
    type_caps: Option<DropCountLimits>,
) -> Option<String>
where
    K: Hash + Eq + Copy + Send + Sync + 'static,
{
    let checked = limit != ItemLimitType::GM;
    if checked
        && let Some(caps) = type_caps
        && with_counts(
            world,
            player,
            limit,
            |counts: &mut LimitTypeCounts, activity| refuses(counts, activity, limit, 1, caps),
        )
    {
        return Some(format!("limit type {limit} handed out its count"));
    }
    if !source_admits(control.source, limit) {
        let source = control.source;
        return Some(format!("given under {limit}, its row's source is {source}"));
    }
    let caps = control.caps;
    if checked
        && !caps.is_unlimited()
        && with_counts(
            world,
            player,
            limit,
            |counts: &mut OutputCounts<K>, activity| refuses(counts, activity, key, rolls, caps),
        )
    {
        return Some(format!("{rolls} more pass its row's counts"));
    }

    None
}

/// Official `checkAndRecordItemLimitOutputCount`: false, counting nothing, past the type's counts.
pub fn check_and_record_output_count(
    world: &mut World,
    player: Entity,
    limit: ItemLimitType,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(caps) = limit_type_caps(&data, limit) else {
        return true;
    };
    let forbids = output_control_forbids(&data);

    with_counts(
        world,
        player,
        limit,
        |counts: &mut LimitTypeCounts, activity| {
            if refuses(counts, activity, limit, 1, caps) && forbids {
                debug!("an output under {limit} refused: the limit type handed out its count");
                return false;
            }
            add_all(counts, activity, limit, 1);
            true
        },
    )
}

/// The limit type's own output counts; none for `GM`, a type without a row or one capping none.
fn limit_type_caps(data: &ResourcePack, limit: ItemLimitType) -> Option<DropCountLimits> {
    let caps = data.item().item_limits.get(limit)?.output_counts;
    (limit != ItemLimitType::GM && !caps.is_unlimited()).then_some(caps)
}

/// Runs `f` on the player's counts, refreshed first, with the activity type `limit` names.
fn with_counts<K, R>(
    world: &mut World,
    player: Entity,
    limit: ItemLimitType,
    f: impl FnOnce(&mut OutputCounts<K>, Option<&TypeName<NewActivityType>>) -> R,
) -> R
where
    K: Hash + Eq + Send + Sync + 'static,
{
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let activity = data
        .try_activity()
        .and_then(|tables| tables.item_limits.activity_type(limit));
    let begins = activity.and_then(|kind| world.get_resource::<ActivityBeginTimes>()?.0.get(kind));
    let begins = begins.cloned().unwrap_or_default();

    let mut entity = world.entity_mut(player);
    let mut counts = entity.entry::<OutputCounts<K>>().or_default().into_mut();
    let counts = &mut *counts;
    if last_boundary(counts.daily_refresh, rules) != last_boundary(now, rules) {
        counts.daily.clear();
        counts.daily_refresh = now;
    }
    if let Some(kind) = activity {
        let record = counts.activities.entry(kind.clone()).or_default();
        if began_since(&begins, record.last_refresh, now) {
            *record = ActivityCounts {
                last_refresh: now,
                counts: HashMap::new(),
            };
        }
    }

    f(counts, activity)
}

/// Official `internalCheckOutputControl`: the daily and activity caps doubled, never the history.
fn refuses<K: Hash + Eq + Send + Sync + 'static>(
    counts: &OutputCounts<K>,
    activity: Option<&TypeName<NewActivityType>>,
    key: K,
    rolls: u32,
    caps: DropCountLimits,
) -> bool {
    let twice = |cap: Option<u32>| cap.map(|cap| cap.saturating_mul(2));
    let activity_counts = activity.and_then(|kind| counts.activities.get(kind));

    passes(&counts.daily, &key, rolls, twice(caps.everyday))
        || passes(&counts.history, &key, rolls, caps.history)
        || activity_counts
            .is_some_and(|held| passes(&held.counts, &key, rolls, twice(caps.activity)))
}

fn add_all<K: Hash + Eq + Copy + Send + Sync + 'static>(
    counts: &mut OutputCounts<K>,
    activity: Option<&TypeName<NewActivityType>>,
    key: K,
    rolls: u32,
) {
    add(&mut counts.daily, key, rolls);
    add(&mut counts.history, key, rolls);
    if let Some(held) = activity.and_then(|kind| counts.activities.get_mut(kind)) {
        add(&mut held.counts, key, rolls);
    }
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

fn passes<K: Hash + Eq>(held: &HashMap<K, u32>, key: &K, rolls: u32, cap: Option<u32>) -> bool {
    let Some(cap) = cap else {
        return false;
    };
    let held = held.get(key).copied().unwrap_or(0);
    held.checked_add(rolls).is_none_or(|total| total > cap)
}

fn add<K: Hash + Eq>(held: &mut HashMap<K, u32>, key: K, rolls: u32) {
    let count = held.entry(key).or_default();
    *count = count.saturating_add(rolls);
}

/// Official `getIsOutputControlCanForbid`: off, a refused output is counted and kept; on in 7.2.
fn output_control_forbids(data: &ResourcePack) -> bool {
    data.item()
        .const_values
        .u32(OUTPUT_CONTROL_SWITCH)
        .is_some_and(|on| on != 0)
}

const OUTPUT_CONTROL_SWITCH: &str = "CONST_VALUE_OUTPUT_CONTROL_SWITCH";

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_resources::{ActivityItemLimits, ActivityTables, ResourcePack};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::basic::testing::{
        ACTIVITY_DROP, EVERYDAY_DROP, HISTORY_DROP, Harness, LEVEL_2_REWARD, LOOT_CHEST_DROP,
        MISSING_REWARD_MAIL, NOW, ONCE_REWARD, ONCE_REWARD_MAIL, OUTPUT_COUNTED_LIMIT,
        SOURCED_DROP, SOURCED_DROP_LIMIT, SOURCED_REWARD, const_values_without, test_pack,
        test_pack_with,
    };
    use crate::item::{RollError, roll_drop};

    const DAY: Duration = Duration::from_secs(86_400);
    /// Winter camp's 3.4 drop limit type, as its snow drifts roll under.
    const CAMP_LIMIT: ItemLimitType = ItemLimitType(2302);
    const CAMP: TypeName<NewActivityType> = TypeName::Known(NewActivityType::WinterCamp);

    fn pack() -> ResourcePack {
        with_camp(test_pack())
    }

    fn with_camp(mut pack: ResourcePack) -> ResourcePack {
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

    fn switched_off() -> Harness {
        let values = const_values_without(OUTPUT_CONTROL_SWITCH);
        let pack = with_camp(test_pack_with(values));
        Harness::restored_on(pack, &Default::default(), NOW, true)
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
    fn a_limit_type_s_output_count_refuses_a_roll_past_twice_its_daily_cap_until_the_reset() {
        let mut harness = harness();
        let counted = OUTPUT_COUNTED_LIMIT;

        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 5, counted), Some(10));
        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 5, counted), Some(10));
        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 1, counted), None);
        harness.set_now(NOW.saturating_add(DAY));
        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 1, counted), Some(2));
        harness.set_now(NOW.saturating_add(DAY * 2));

        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 1, counted), None);
        let counts = harness
            .world
            .get::<LimitTypeCounts>(harness.player)
            .unwrap();
        assert_eq!(counts.history, [(counted, 3)].into());
    }

    #[test]
    fn a_roll_its_row_refuses_leaves_the_limit_type_s_count_alone() {
        let mut harness = harness();
        let counted = OUTPUT_COUNTED_LIMIT;

        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 1, counted), Some(2));
        assert_eq!(roll(&mut harness, HISTORY_DROP, 3, counted), None);

        let counts = harness.world.get::<LimitTypeCounts>(harness.player);
        assert_eq!(counts.unwrap().history, [(counted, 1)].into());
        assert_eq!(roll(&mut harness, LOOT_CHEST_DROP, 1, counted), Some(2));
    }

    #[test]
    fn an_other_output_counts_once_a_call_and_is_refused_past_twice_the_daily_cap() {
        let mut harness = harness();
        let player = harness.player;
        let counted = OUTPUT_COUNTED_LIMIT;
        let gm = ItemLimitType::GM;

        let first = check_and_record_output_count(&mut harness.world, player, counted);
        let second = check_and_record_output_count(&mut harness.world, player, counted);
        let third = check_and_record_output_count(&mut harness.world, player, counted);
        let gm_passes = check_and_record_output_count(&mut harness.world, player, gm);
        let uncounted = check_and_record_output_count(&mut harness.world, player, CAMP_LIMIT);

        assert!(first && second && !third);
        assert!(gm_passes && uncounted);
        let counts = harness.world.get::<LimitTypeCounts>(player).unwrap();
        assert_eq!(counts.daily, [(counted, 2)].into());
    }

    #[test]
    fn with_the_output_control_switch_off_a_refused_roll_or_output_drops_and_counts() {
        let mut harness = switched_off();
        let player = harness.player;
        let (none, counted) = (ItemLimitType::NONE, OUTPUT_COUNTED_LIMIT);
        let monster = ItemLimitType::MONSTER_EXCEL_DROP;

        assert_eq!(roll(&mut harness, HISTORY_DROP, 3, none), Some(3));
        assert_eq!(roll(&mut harness, SOURCED_DROP, 1, monster), Some(1));
        let outputs =
            [(); 3].map(|()| check_and_record_output_count(&mut harness.world, player, counted));

        assert_eq!(outputs, [true; 3]);
        let counts = harness.world.get::<DropCounts>(player).unwrap();
        assert_eq!(counts.history, [(HISTORY_DROP, 3)].into());
        let counts = harness.world.get::<LimitTypeCounts>(player).unwrap();
        assert_eq!(counts.daily, [(counted, 3)].into());
    }

    fn reward(harness: &mut Harness, reward: RewardId, limit: ItemLimitType) -> bool {
        let player = harness.player;
        check_and_record_reward(&mut harness.world, player, reward, limit)
    }

    #[test]
    fn a_reward_s_history_limit_refuses_its_second_grant_and_counts_nothing() {
        let mut harness = harness();
        let none = ItemLimitType::NONE;

        assert!(reward(&mut harness, ONCE_REWARD, none));
        assert!(!reward(&mut harness, ONCE_REWARD, none));
        harness.set_now(NOW.saturating_add(DAY * 400));

        assert!(!reward(&mut harness, ONCE_REWARD, none));
        let counts = harness.world.get::<RewardCounts>(harness.player).unwrap();
        assert_eq!(counts.history, [(ONCE_REWARD, 1)].into());
    }

    #[test]
    fn a_reward_under_another_limit_type_than_its_source_type_is_refused() {
        let mut harness = harness();

        assert!(!reward(
            &mut harness,
            SOURCED_REWARD,
            ItemLimitType::MONSTER_EXCEL_DROP
        ));
        assert!(reward(&mut harness, SOURCED_REWARD, SOURCED_DROP_LIMIT));
        assert!(reward(&mut harness, SOURCED_REWARD, ItemLimitType::GM));

        assert!(reward(&mut harness, SOURCED_REWARD, ItemLimitType::NONE));
    }

    #[test]
    fn a_reward_counts_once_under_its_limit_type_and_is_refused_past_twice_the_daily_cap() {
        let mut harness = harness();
        let counted = OUTPUT_COUNTED_LIMIT;

        assert!(reward(&mut harness, LEVEL_2_REWARD, counted));
        assert!(reward(&mut harness, LEVEL_2_REWARD, counted));
        assert!(!reward(&mut harness, LEVEL_2_REWARD, counted));

        let counts = harness.world.get::<LimitTypeCounts>(harness.player);
        assert_eq!(counts.unwrap().daily, [(counted, 2)].into());
        assert!(harness.world.get::<RewardCounts>(harness.player).is_none());
    }

    #[test]
    fn a_gm_reward_skips_the_check_but_counts_and_an_unknown_one_is_refused() {
        let mut harness = harness();

        assert!(reward(&mut harness, ONCE_REWARD, ItemLimitType::GM));
        assert!(reward(&mut harness, ONCE_REWARD, ItemLimitType::GM));
        assert!(!reward(&mut harness, ONCE_REWARD, ItemLimitType::NONE));

        assert!(!reward(&mut harness, RewardId(1), ItemLimitType::NONE));
        let counts = harness.world.get::<RewardCounts>(harness.player).unwrap();
        assert_eq!(counts.history, [(ONCE_REWARD, 2)].into());
    }

    #[test]
    fn with_the_output_control_switch_off_a_refused_reward_is_kept_and_counted() {
        let mut harness = switched_off();
        let none = ItemLimitType::NONE;
        let monster = ItemLimitType::MONSTER_EXCEL_DROP;

        assert!(reward(&mut harness, ONCE_REWARD, none));
        assert!(reward(&mut harness, ONCE_REWARD, none));
        assert!(reward(&mut harness, SOURCED_REWARD, monster));

        assert!(reward(&mut harness, RewardId(1), none));
        let counts = harness.world.get::<RewardCounts>(harness.player).unwrap();
        assert_eq!(counts.history, [(ONCE_REWARD, 2)].into());
    }

    fn mail_reward(harness: &mut Harness, config_id: u32) -> bool {
        let player = harness.player;
        let limit = ItemLimitType::ACTIVITY_CONDITION_MAIL_REWARD;
        check_and_record_mail_reward(&mut harness.world, player, config_id, limit)
    }

    #[test]
    fn a_template_s_reward_past_its_counts_refuses_the_mail_and_counts_nothing() {
        let mut harness = harness();

        assert!(mail_reward(&mut harness, ONCE_REWARD_MAIL));
        assert!(!mail_reward(&mut harness, ONCE_REWARD_MAIL));

        let counts = harness.world.get::<RewardCounts>(harness.player).unwrap();
        assert_eq!(counts.history, [(ONCE_REWARD, 1)].into());
    }

    #[test]
    fn a_template_without_a_reward_passes_and_one_naming_no_reward_row_is_refused() {
        let mut harness = switched_off();
        let unknown_template = 1;

        assert!(mail_reward(&mut harness, unknown_template));
        assert!(!mail_reward(&mut harness, MISSING_REWARD_MAIL));
    }

    #[test]
    fn the_reward_counts_survive_a_save() {
        let mut harness = harness();
        reward(&mut harness, ONCE_REWARD, ItemLimitType::NONE);
        let counts = harness.world.get::<RewardCounts>(harness.player).cloned();

        let restored = Harness::restored_on(pack(), &harness.snapshot(), NOW, false);

        let reloaded = restored.world.get::<RewardCounts>(restored.player).cloned();
        assert_eq!(reloaded, counts);
        assert!(counts.is_some());
    }

    #[test]
    fn the_drop_counts_survive_a_save() {
        let mut harness = harness();
        begins(&mut harness, &[NOW]);
        roll(&mut harness, EVERYDAY_DROP, 1, ItemLimitType::NONE);
        roll(&mut harness, ACTIVITY_DROP, 1, CAMP_LIMIT);
        roll(&mut harness, LOOT_CHEST_DROP, 1, OUTPUT_COUNTED_LIMIT);
        let counts = harness.world.get::<DropCounts>(harness.player).cloned();
        let type_counts = harness
            .world
            .get::<LimitTypeCounts>(harness.player)
            .cloned();

        let restored = Harness::restored_on(pack(), &harness.snapshot(), NOW, false);

        let reloaded = restored.world.get::<DropCounts>(restored.player).cloned();
        assert_eq!(reloaded, counts);
        let reloaded = restored
            .world
            .get::<LimitTypeCounts>(restored.player)
            .cloned();
        assert_eq!(reloaded, type_counts);
        assert!(type_counts.is_some());
        assert!(counts.is_some_and(|counts| counts.activities[&CAMP].counts.len() == 1));
    }
}
