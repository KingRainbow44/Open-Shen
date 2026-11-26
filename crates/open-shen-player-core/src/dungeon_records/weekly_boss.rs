//! Official weekly boss resin discount: a week's first boss chest claims cost less resin.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::WeeklyBossResinDiscountInfo;
use open_shen_resources::{DungeonEntryRow, ResourcePack};
use open_shen_types::{DungeonId, GroupId, SceneId, UnixMillis};

use super::{DungeonRecords, WeeklyBoss};
use crate::basic::daily::DailyRules;

/// `"3", "0.5", "3:133002259"`: claims a week, the ratio, then `scene:group;...` world bosses.
const DISCOUNT_PARAM: &str = "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeeklyBossRules {
    pub discount_claims: u32,
    pub discount_ratio: f32,
    /// Official `isWorldWeeklyBossGroup`: the open-world weekly bosses.
    pub world_groups: BTreeSet<(SceneId, GroupId)>,
    /// Official `trial_dungeon_id_set`: the dungeons a `DUNGEON_ENTRY_TYPE_TRIAL` entry lists.
    pub dungeons: BTreeSet<DungeonId>,
}

impl WeeklyBossRules {
    /// Needs the item and dungeon areas; a missing or malformed const discounts nothing.
    pub fn from_pack(data: &ResourcePack) -> Self {
        let param = data.item().const_values.get(DISCOUNT_PARAM).unwrap_or(&[]);
        let slot = |index: usize| param.get(index).map_or("", String::as_str);
        let dungeons = data
            .dungeon()
            .entries
            .iter()
            .filter(|entry| entry.entry_type == DungeonEntryRow::TRIAL)
            .flat_map(|entry| entry.cooldown_tips_dungeon_id.iter().copied())
            .collect();

        Self {
            discount_claims: slot(0).parse().unwrap_or(0),
            discount_ratio: slot(1).parse().unwrap_or(1.0),
            world_groups: world_groups(slot(2)),
            dungeons,
        }
    }
}

/// Official `rewriteWeeklyBossResinDiscountParam`; a malformed pair is skipped.
fn world_groups(list: &str) -> BTreeSet<(SceneId, GroupId)> {
    list.split(';')
        .filter_map(|pair| {
            let (scene, group) = pair.split_once(':')?;
            Some((
                SceneId(scene.trim().parse().ok()?),
                GroupId(group.trim().parse().ok()?),
            ))
        })
        .collect()
}

/// Official `BossChestComp::isWeeklyBossChest`; `dungeon` is the chest's dungeon, if it has one.
pub fn is_weekly_boss_chest(
    rules: &WeeklyBossRules,
    dungeon: Option<DungeonId>,
    scene: SceneId,
    group: GroupId,
) -> bool {
    match dungeon {
        Some(dungeon) => rules.dungeons.contains(&dungeon),
        None => rules.world_groups.contains(&(scene, group)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeeklyBossCost {
    pub resin: u32,
    /// Counted with `count_weekly_discount` once the claim is paid.
    pub discounted: bool,
}

/// Official `getResinCost` for a weekly boss chest: `ceil(original * ratio)` while claims remain.
pub fn weekly_boss_cost(
    world: &World,
    player: Entity,
    rules: &WeeklyBossRules,
    original_resin: u32,
) -> WeeklyBossCost {
    if discounts_used(world, player) >= rules.discount_claims {
        return WeeklyBossCost {
            resin: original_resin,
            discounted: false,
        };
    }

    WeeklyBossCost {
        resin: discounted(rules, original_resin),
        discounted: true,
    }
}

fn discounted(rules: &WeeklyBossRules, original_resin: u32) -> u32 {
    (original_resin as f32 * rules.discount_ratio).ceil() as u32
}

/// Official `fillWeeklyBossResinDiscountInfo`: `resin_cost` stays discounted once claims run out.
pub fn discount_info(
    world: &World,
    player: Entity,
    rules: &WeeklyBossRules,
    original_resin: u32,
) -> WeeklyBossResinDiscountInfo {
    WeeklyBossResinDiscountInfo {
        discount_num: discounts_used(world, player),
        discount_num_limit: rules.discount_claims,
        resin_cost: discounted(rules, original_resin),
        original_resin_cost: original_resin,
        ..WeeklyBossResinDiscountInfo::default()
    }
}

/// Official `getWeekTime(now) + 7 days`: the next Monday daily reset.
pub(super) fn next_week_start(world: &World) -> UnixMillis {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let monday = rules.timezone.monday(now, reset_ms(rules));
    rules.timezone.day_start(monday + 7, reset_ms(rules))
}

/// Official `addWeeklyBossResinDiscountNum`.
pub fn count_weekly_discount(world: &mut World, player: Entity) {
    let used = discounts_used(world, player);
    let now = world.resource::<WallClock>().now();
    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
    records.weekly_boss = WeeklyBoss {
        discounts_used: used + 1,
        // Never back: a later week a rewind left the stamp in keeps holding this claim.
        last_discount: records.weekly_boss.last_discount.max(now),
    };
}

/// Official `refreshAndGetWeeklyBossResinDiscountNum`: a claim from an earlier week counts none.
fn discounts_used(world: &World, player: Entity) -> u32 {
    let Some(records) = world.get::<DungeonRecords>(player) else {
        return 0;
    };
    let weekly = records.weekly_boss;
    if this_week_or_later(world, weekly.last_discount) {
        weekly.discounts_used
    } else {
        0
    }
}

/// Official `isSameWeek` against now, but a stamp at a later clock holds through its own week.
pub(super) fn this_week_or_later(world: &World, at: UnixMillis) -> bool {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let monday = |at| rules.timezone.monday(at, reset_ms(rules));

    monday(at) >= monday(now)
}

/// Official `getTimeWeekDay(now, time offset)`: Monday 1 to Sunday 7, days start at the reset.
pub fn week_day(at: UnixMillis, rules: DailyRules) -> u32 {
    rules.timezone.week_day(at, reset_ms(rules))
}

fn reset_ms(rules: DailyRules) -> i64 {
    i64::from(rules.reset_hour) * 3_600_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::Harness;

    /// Monday 2026-11-23, 04:00 UTC, the first weekly reset after `NOW`.
    const MONDAY_RESET: UnixMillis = UnixMillis(1_795_406_400_000);

    fn rules() -> WeeklyBossRules {
        WeeklyBossRules {
            discount_claims: 3,
            discount_ratio: 0.5,
            ..WeeklyBossRules::default()
        }
    }

    #[test]
    fn the_discount_group_list_parses_scene_and_group_pairs() {
        let groups = world_groups("3:133002259;6:1000:x; bad ;7 : 8");

        let expected = [(SceneId(3), GroupId(133_002_259)), (SceneId(7), GroupId(8))];
        assert_eq!(groups, expected.into());
    }

    #[test]
    fn a_trial_entry_dungeon_chest_is_a_weekly_boss_chest() {
        let rules = WeeklyBossRules {
            dungeons: [DungeonId(103)].into(),
            world_groups: [(SceneId(3), GroupId(133_002_259))].into(),
            ..rules()
        };

        assert!(is_weekly_boss_chest(
            &rules,
            Some(DungeonId(103)),
            SceneId(20),
            GroupId(1)
        ));
        assert!(!is_weekly_boss_chest(
            &rules,
            Some(DungeonId(6)),
            SceneId(20),
            GroupId(1)
        ));
        let world_group = (SceneId(3), GroupId(133_002_259));
        assert!(!is_weekly_boss_chest(
            &rules,
            Some(DungeonId(6)),
            world_group.0,
            world_group.1
        ));
    }

    #[test]
    fn an_open_world_chest_in_a_listed_group_is_a_weekly_boss_chest() {
        let rules = WeeklyBossRules {
            world_groups: [(SceneId(3), GroupId(133_002_259))].into(),
            ..rules()
        };

        assert!(is_weekly_boss_chest(
            &rules,
            None,
            SceneId(3),
            GroupId(133_002_259)
        ));
        assert!(!is_weekly_boss_chest(
            &rules,
            None,
            SceneId(3),
            GroupId(133_002_260)
        ));
    }

    #[test]
    fn the_first_three_weekly_boss_claims_cost_half() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let mut costs = Vec::new();
        for _ in 0..4 {
            let cost = weekly_boss_cost(&harness.world, player, &rules(), 60);
            if cost.discounted {
                count_weekly_discount(&mut harness.world, player);
            }
            costs.push(cost.resin);
        }

        assert_eq!(costs, [30, 30, 30, 60]);
    }

    #[test]
    fn weekly_boss_cost_rounds_up() {
        let harness = Harness::spawned();

        let cost = weekly_boss_cost(&harness.world, harness.player, &rules(), 41);

        assert_eq!(
            cost,
            WeeklyBossCost {
                resin: 21,
                discounted: true
            }
        );
    }

    #[test]
    fn the_discount_info_counts_the_week_and_keeps_the_discounted_price_past_the_limit() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let fresh = discount_info(&harness.world, player, &rules(), 60);
        for _ in 0..3 {
            count_weekly_discount(&mut harness.world, player);
        }

        let spent = discount_info(&harness.world, player, &rules(), 60);

        let info = |discount_num| WeeklyBossResinDiscountInfo {
            discount_num,
            discount_num_limit: 3,
            resin_cost: 30,
            original_resin_cost: 60,
            ..WeeklyBossResinDiscountInfo::default()
        };
        assert_eq!(fresh, info(0));
        assert_eq!(spent, info(3));
    }

    #[test]
    fn the_next_week_starts_at_the_coming_monday_reset() {
        let mut harness = Harness::spawned();

        let from_wednesday = next_week_start(&harness.world);
        harness.set_now(UnixMillis(MONDAY_RESET.0 - 1));
        let from_the_last_moment = next_week_start(&harness.world);
        harness.set_now(MONDAY_RESET);
        let from_the_reset = next_week_start(&harness.world);

        assert_eq!(from_wednesday, MONDAY_RESET);
        assert_eq!(from_the_last_moment, MONDAY_RESET);
        assert_eq!(from_the_reset, UnixMillis(MONDAY_RESET.0 + 7 * 86_400_000));
    }

    #[test]
    fn a_claim_at_a_rewound_clock_counts_for_the_later_week_it_holds() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let later_week = UnixMillis(MONDAY_RESET.0 + 86_400_000);
        harness.set_now(later_week);
        count_weekly_discount(&mut harness.world, player);

        rewind_wall_clock(&mut harness.world, UnixMillis(MONDAY_RESET.0 - 1));
        count_weekly_discount(&mut harness.world, player);
        harness.set_now(UnixMillis(later_week.0 + 86_400_000));

        let info = discount_info(&harness.world, player, &rules(), 60);
        assert_eq!(info.discount_num, 2);
    }

    #[test]
    fn the_weekly_counter_resets_on_monday() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.set_now(UnixMillis(MONDAY_RESET.0 - 1));
        for _ in 0..3 {
            count_weekly_discount(&mut harness.world, player);
        }
        let sunday = weekly_boss_cost(&harness.world, player, &rules(), 60);

        harness.set_now(MONDAY_RESET);
        let monday = weekly_boss_cost(&harness.world, player, &rules(), 60);

        assert_eq!((sunday.resin, monday.resin), (60, 30));
    }

    #[test]
    fn claims_at_a_later_clock_hold_through_their_own_week_after_a_rewind() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let next_week = MONDAY_RESET.0 + 7 * 86_400_000;
        harness.set_now(UnixMillis(MONDAY_RESET.0 + 86_400_000));
        for _ in 0..3 {
            count_weekly_discount(&mut harness.world, player);
        }

        rewind_wall_clock(&mut harness.world, UnixMillis(MONDAY_RESET.0 - 1));
        let mut costs = vec![weekly_boss_cost(&harness.world, player, &rules(), 60).resin];
        for now in [next_week - 1, next_week] {
            harness.set_now(UnixMillis(now));
            costs.push(weekly_boss_cost(&harness.world, player, &rules(), 60).resin);
        }

        assert_eq!(costs, [60, 60, 30]);
    }

    #[test]
    fn the_week_day_turns_at_the_daily_reset_not_at_midnight() {
        let rules = DailyRules::default();
        let before = UnixMillis(MONDAY_RESET.0 - 1);
        let saturday_noon = UnixMillis(MONDAY_RESET.0 - 40 * 3_600_000);

        assert_eq!(week_day(MONDAY_RESET, rules), 1);
        assert_eq!(week_day(before, rules), 7);
        assert_eq!(week_day(saturday_noon, rules), 6);
    }

    #[test]
    fn the_week_day_follows_the_region_time_zone() {
        let rules = DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        };
        let local_monday_reset = UnixMillis(MONDAY_RESET.0 - 8 * 3_600_000);

        assert_eq!(week_day(local_monday_reset, rules), 1);
        assert_eq!(week_day(UnixMillis(local_monday_reset.0 - 1), rules), 7);
    }
}
