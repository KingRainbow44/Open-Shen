use std::collections::BTreeSet;

use open_shen_resources::ResourcePack;
use open_shen_types::{DungeonId, UnixMillis};

use crate::basic::daily::DailyRules;

/// Official `getDungeonSetByRosterID`: the open pool of `now`, ascending; empty off a row.
pub fn roster_dungeons(
    data: &ResourcePack,
    roster_id: u32,
    now: UnixMillis,
    rules: DailyRules,
) -> BTreeSet<DungeonId> {
    let Some(row) = data.dungeon().rosters.get(roster_id) else {
        return BTreeSet::new();
    };
    let open = row.open_time.in_zone(rules.timezone);
    let cycle_ms = u64::from(row.cycle_time) * 60_000;
    if row.roster_pool.is_empty() || cycle_ms == 0 || now < open {
        return BTreeSet::new();
    }

    // Official counts whole seconds on both sides.
    let passed_s = now.0 / 1000 - open.0 / 1000;
    let cycles = passed_s / (cycle_ms / 1000);
    let index = (cycles % row.roster_pool.len() as u64) as usize;
    row.roster_pool[index]
        .dungeon_list
        .iter()
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        DungeonRosterPool, DungeonRosterRow, DungeonTables, LocalTime, Table,
    };

    use super::*;

    const WEEK_MS: u64 = 7 * 86_400_000;

    /// 2021-02-22 04:00 in UTC+8, the 7.2 row's open time.
    const OPEN: UnixMillis = UnixMillis(1_613_937_600_000);

    fn rules() -> DailyRules {
        DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        }
    }

    fn pack(cycle_time: u32, pools: &[&[u32]]) -> ResourcePack {
        let roster_pool = pools
            .iter()
            .map(|ids| DungeonRosterPool {
                dungeon_list: ids.iter().copied().map(DungeonId).collect(),
            })
            .collect();
        let row = DungeonRosterRow {
            id: 1,
            cycle_time,
            open_time: LocalTime::parse("2021-02-22 04:00:00").unwrap(),
            roster_pool,
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(DungeonTables {
            rosters: Table::from_rows("DungeonRosterConfigData.json", vec![row]).unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    fn ids(list: &[u32]) -> BTreeSet<DungeonId> {
        list.iter().copied().map(DungeonId).collect()
    }

    #[test]
    fn each_whole_cycle_since_the_open_moves_to_the_next_pool_and_wraps() {
        let pack = pack(10080, &[&[113, 110], &[114], &[]]);
        let at = |weeks: u64, extra: u64| UnixMillis(OPEN.0 + weeks * WEEK_MS + extra);

        assert_eq!(roster_dungeons(&pack, 1, OPEN, rules()), ids(&[110, 113]));
        assert_eq!(
            roster_dungeons(&pack, 1, at(0, WEEK_MS - 1000), rules()),
            ids(&[110, 113])
        );
        assert_eq!(roster_dungeons(&pack, 1, at(1, 0), rules()), ids(&[114]));
        assert!(roster_dungeons(&pack, 1, at(2, 0), rules()).is_empty());
        assert_eq!(
            roster_dungeons(&pack, 1, at(3, 0), rules()),
            ids(&[110, 113])
        );
    }

    #[test]
    fn the_open_time_is_read_in_the_daily_zone() {
        let pack = pack(10080, &[&[110], &[114]]);
        let utc = DailyRules {
            timezone: "UTC".parse().unwrap(),
            ..rules()
        };
        let before_utc_open = UnixMillis(OPEN.0 + WEEK_MS + 3_600_000);

        assert_eq!(
            roster_dungeons(&pack, 1, before_utc_open, rules()),
            ids(&[114])
        );
        assert_eq!(roster_dungeons(&pack, 1, before_utc_open, utc), ids(&[110]));
    }

    #[test]
    fn nothing_opens_before_the_open_time_off_a_row_or_without_a_cycle_or_pool() {
        let early = UnixMillis(OPEN.0 - 1000);

        assert!(roster_dungeons(&pack(10080, &[&[110]]), 1, early, rules()).is_empty());
        assert!(roster_dungeons(&pack(10080, &[&[110]]), 2, OPEN, rules()).is_empty());
        assert!(roster_dungeons(&pack(0, &[&[110]]), 1, OPEN, rules()).is_empty());
        assert!(roster_dungeons(&pack(10080, &[]), 1, OPEN, rules()).is_empty());
    }
}
