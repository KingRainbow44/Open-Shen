//! Official `fillDungeonEntryInfo`: what an entrance panel shows of each dungeon.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::DungeonEntryInfo;
use open_shen_resources::{DungeonRow, DungeonSerialRow, ResourcePack};
use open_shen_types::DungeonId;

use super::DungeonRecords;
use super::weekly_boss::{WeeklyBossRules, discount_info, next_week_start};

/// One entry per dungeon, in order; 7.2 has no `left_times`, start, end or boss chest fields.
pub fn entry_info(
    world: &World,
    player: Entity,
    rules: &WeeklyBossRules,
    dungeons: &[DungeonId],
) -> Vec<DungeonEntryInfo> {
    dungeons
        .iter()
        .map(|&dungeon| fill(world, player, rules, dungeon))
        .collect()
}

fn fill(
    world: &World,
    player: Entity,
    rules: &WeeklyBossRules,
    dungeon: DungeonId,
) -> DungeonEntryInfo {
    let is_passed = world
        .get::<DungeonRecords>(player)
        .is_some_and(|records| records.passed.contains(&dungeon));
    let mut entry = DungeonEntryInfo {
        dungeon_id: dungeon.0,
        is_passed,
        ..DungeonEntryInfo::default()
    };

    let data = &world.resource::<GameData>().0;
    let Some(serial) = boss_serial(data, dungeon) else {
        return entry;
    };

    entry.next_refresh_time = u32::try_from(next_week_start(world).as_secs()).unwrap_or(u32::MAX);
    if rules.dungeons.contains(&dungeon) {
        let discount = discount_info(world, player, rules, serial.take_cost);
        entry.weekly_boss_resin_discount_info = Some(discount);
    }

    entry
}

/// Official reads the serial of `DUNGEON_BOSS` rows only.
fn boss_serial(data: &ResourcePack, dungeon: DungeonId) -> Option<&DungeonSerialRow> {
    let tables = data.dungeon();
    let row = tables.dungeons.get(dungeon)?;
    if row.dungeon_type != DungeonRow::BOSS {
        return None;
    }
    tables.serials.get(row.serial_id)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::WeeklyBossResinDiscountInfo;
    use open_shen_resources::{DungeonTables, Table};

    use super::*;
    use crate::basic::testing::{Harness, NOW, test_pack};
    use crate::dungeon_records::count_weekly_discount;

    const DOMAIN: DungeonId = DungeonId(5008);
    /// A weekly boss: a `DUNGEON_BOSS` row under a trial entry, serial 1003.
    const WEEKLY_BOSS: DungeonId = DungeonId(103);
    /// A `DUNGEON_BOSS` row under no trial entry, serial 1002.
    const BOSS: DungeonId = DungeonId(110);
    /// A `DUNGEON_BOSS` row whose serial has no row.
    const STRAY_BOSS: DungeonId = DungeonId(111);
    /// Monday 2026-11-23, 04:00 UTC, the first weekly reset after `NOW`.
    const MONDAY_RESET_SECS: u32 = 1_795_406_400;

    fn harness() -> Harness {
        let row = |id, dungeon_type: &str, serial_id| DungeonRow {
            id,
            dungeon_type: dungeon_type.to_owned(),
            serial_id,
            ..DungeonRow::default()
        };
        let dungeons = vec![
            row(DOMAIN, "DUNGEON_DAILY_FIGHT", 0),
            row(WEEKLY_BOSS, DungeonRow::BOSS, 1003),
            row(BOSS, DungeonRow::BOSS, 1002),
            row(STRAY_BOSS, DungeonRow::BOSS, 4040),
        ];
        let serial = |id, take_cost| DungeonSerialRow {
            id,
            max_take_num: 1,
            take_cost,
        };
        let serials = vec![serial(1003, 60), serial(1002, 0)];
        let mut pack = test_pack();
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            serials: Table::from_rows("serials", serials).unwrap(),
            ..DungeonTables::default()
        });
        Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true)
    }

    fn rules() -> WeeklyBossRules {
        WeeklyBossRules {
            discount_claims: 3,
            discount_ratio: 0.5,
            dungeons: [WEEKLY_BOSS].into(),
            ..WeeklyBossRules::default()
        }
    }

    fn pass(harness: &mut Harness, dungeon: DungeonId) {
        let mut entity = harness.world.entity_mut(harness.player);
        let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
        records.passed.insert(dungeon);
    }

    #[test]
    fn each_entry_names_its_dungeon_and_whether_the_player_passed_it() {
        let mut harness = harness();
        pass(&mut harness, DOMAIN);

        let entries = entry_info(&harness.world, harness.player, &rules(), &[BOSS, DOMAIN]);

        let ids: Vec<_> = entries.iter().map(|entry| entry.dungeon_id).collect();
        assert_eq!(ids, [BOSS.0, DOMAIN.0]);
        assert!(!entries[0].is_passed);
        assert!(entries[1].is_passed);
    }

    #[test]
    fn a_boss_dungeon_with_a_serial_refreshes_at_the_next_monday_reset() {
        let harness = harness();

        let entries = entry_info(&harness.world, harness.player, &rules(), &[BOSS]);

        assert_eq!(entries[0].next_refresh_time, MONDAY_RESET_SECS);
        assert_eq!(entries[0].weekly_boss_resin_discount_info, None);
    }

    #[test]
    fn a_weekly_boss_entry_carries_the_week_discount() {
        let mut harness = harness();
        let player = harness.player;
        count_weekly_discount(&mut harness.world, player);

        let entries = entry_info(&harness.world, player, &rules(), &[WEEKLY_BOSS]);

        let discount = WeeklyBossResinDiscountInfo {
            discount_num: 1,
            discount_num_limit: 3,
            resin_cost: 30,
            original_resin_cost: 60,
            ..WeeklyBossResinDiscountInfo::default()
        };
        assert_eq!(entries[0].weekly_boss_resin_discount_info, Some(discount));
        assert_eq!(entries[0].next_refresh_time, MONDAY_RESET_SECS);
    }

    #[test]
    fn neither_a_plain_dungeon_nor_a_boss_without_its_serial_row_refreshes() {
        let harness = harness();

        let entries = entry_info(
            &harness.world,
            harness.player,
            &rules(),
            &[DOMAIN, STRAY_BOSS],
        );

        for entry in &entries {
            assert_eq!(entry.next_refresh_time, 0);
            assert_eq!(entry.weekly_boss_resin_discount_info, None);
        }
    }
}
