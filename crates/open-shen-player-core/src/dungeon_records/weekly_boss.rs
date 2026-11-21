//! Official weekly boss resin discount: a week's first boss chest claims cost less resin.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::{DungeonEntryRow, ResourcePack};
use open_shen_types::{DungeonId, GroupId, SceneId, UnixMillis};

use super::{DungeonRecords, WeeklyBoss};
use crate::basic::daily::DailyRules;

/// `"3", "0.5", "3:133002259"`: claims a week, the ratio, then `scene:group;...` world bosses.
const DISCOUNT_PARAM: &str = "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM";

const DAY_MS: i64 = 86_400_000;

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
        resin: (original_resin as f32 * rules.discount_ratio).ceil() as u32,
        discounted: true,
    }
}

/// Official `addWeeklyBossResinDiscountNum`.
pub fn count_weekly_discount(world: &mut World, player: Entity) {
    let used = discounts_used(world, player);
    let now = world.resource::<WallClock>().now();
    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
    records.weekly_boss = WeeklyBoss {
        discounts_used: used + 1,
        last_discount: now,
    };
}

/// Official `refreshAndGetWeeklyBossResinDiscountNum`: a claim from an earlier week counts none.
fn discounts_used(world: &World, player: Entity) -> u32 {
    let Some(records) = world.get::<DungeonRecords>(player) else {
        return 0;
    };
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let weekly = records.weekly_boss;
    if week_of(weekly.last_discount, rules) == week_of(now, rules) {
        weekly.discounts_used
    } else {
        0
    }
}

/// Weeks start on Monday at the daily reset hour; 1970-01-01 was a Thursday.
fn week_of(at: UnixMillis, rules: DailyRules) -> i64 {
    let offset = i64::from(rules.utc_offset_minutes) * 60_000;
    let reset = i64::from(rules.reset_hour) * 3_600_000;
    let day = (at.0 as i64 + offset - reset).div_euclid(DAY_MS);

    (day + 3).div_euclid(7)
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
}
