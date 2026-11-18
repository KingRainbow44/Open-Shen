use open_shen_resources::{PlayerLevelRow, Table};
use tracing::warn;

/// One exp gain walked over the level table.
#[derive(Debug, PartialEq, Eq)]
pub struct ExpStep {
    pub level: u32,
    pub exp: u32,
    /// Exp past the game's max total exp, removed from `exp`.
    pub spilled: u64,
    /// The player was already at the max total exp before this gain.
    pub was_at_max: bool,
}

/// The official `tryLevelUp` walk: at `cap` every point stays stored, past the max total it spills.
pub fn apply_exp(
    table: &Table<PlayerLevelRow>,
    level: u32,
    exp: u32,
    gain: u32,
    cap: u32,
) -> ExpStep {
    let max_level = table.iter().map(|row| row.level).max().unwrap_or(1);
    let max_total = total_exp(table, max_level);
    let was_at_max = total_exp(table, level) + u64::from(exp) >= max_total;
    let mut level = level;
    let mut exp = u64::from(exp) + u64::from(gain);
    while let Some(row) = table.get(level) {
        if exp < u64::from(row.exp) || level >= max_level || level >= cap {
            break;
        }
        if !table.contains(level + 1) {
            warn!(
                "no player level {} in the table; exp stays at {level}",
                level + 1
            );
            break;
        }
        exp -= u64::from(row.exp);
        level += 1;
    }
    let over = (total_exp(table, level) + exp).saturating_sub(max_total);
    let spilled = over.min(exp);
    ExpStep {
        level,
        exp: u32::try_from(exp - spilled).unwrap_or(u32::MAX),
        spilled,
        was_at_max,
    }
}

/// Exp from level 1 to the start of `level`, the official `total_exp` of its row.
fn total_exp(table: &Table<PlayerLevelRow>, level: u32) -> u64 {
    table
        .iter()
        .filter(|row| row.level < level)
        .map(|row| u64::from(row.exp))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `exp` of levels 1 to 60 in the 7.2 `PlayerLevelExcelConfigData`.
    const EXP_7_2: [u32; 60] = [
        375, 500, 625, 725, 850, 950, 1075, 1200, 1300, 1425, 1525, 1650, 1775, 1875, 2000, 2375,
        2500, 2625, 2775, 2825, 3425, 3725, 4000, 4300, 4575, 4875, 5150, 5450, 5725, 6025, 6300,
        6600, 6900, 7175, 7475, 7750, 8050, 8325, 8625, 10550, 11525, 12475, 13450, 14400, 15350,
        16325, 17275, 18250, 19200, 26400, 28800, 31200, 33600, 36000, 232350, 258950, 285750,
        312825, 340125, 0,
    ];
    const MAX_TOTAL: u32 = 1_880_200;

    // Not needless: 017 rows gain fields on another branch.
    #[allow(clippy::needless_update)]
    fn row(level: u32, exp: u32) -> PlayerLevelRow {
        PlayerLevelRow {
            level,
            exp,
            ..Default::default()
        }
    }

    fn table() -> Table<PlayerLevelRow> {
        let rows = (1..=60)
            .zip(EXP_7_2)
            .map(|(level, exp)| row(level, exp))
            .collect();
        Table::from_rows("PlayerLevelExcelConfigData.json", rows).unwrap()
    }

    fn step(level: u32, exp: u32, spilled: u64, was_at_max: bool) -> ExpStep {
        ExpStep {
            level,
            exp,
            spilled,
            was_at_max,
        }
    }

    #[test]
    fn apply_exp_crosses_each_threshold_of_the_7_2_table() {
        let table = table();
        assert_eq!(apply_exp(&table, 1, 0, 374, 60), step(1, 374, 0, false));
        assert_eq!(apply_exp(&table, 1, 0, 375, 60), step(2, 0, 0, false));
        assert_eq!(apply_exp(&table, 1, 0, 375 + 500, 60), step(3, 0, 0, false));
        assert_eq!(
            apply_exp(&table, 1, 100, 375 + 500 + 625, 60),
            step(4, 100, 0, false)
        );
    }

    #[test]
    fn exp_at_a_quest_locked_cap_is_all_kept_past_the_next_level() {
        let table = table();
        let gain = 2_825 + 3_425 + 100;
        assert_eq!(apply_exp(&table, 20, 0, gain, 20), step(20, gain, 0, false));
    }

    #[test]
    fn exp_kept_at_a_cap_levels_up_when_the_cap_lifts() {
        let table = table();
        let stored = 2_825 + 3_425 + 100;
        assert_eq!(
            apply_exp(&table, 20, stored, 0, 25),
            step(22, 100, 0, false)
        );
    }

    #[test]
    fn exp_at_level_sixty_is_all_spilled() {
        let table = table();
        assert_eq!(apply_exp(&table, 60, 0, 100, 60), step(60, 0, 100, true));
    }

    #[test]
    fn a_gain_near_u32_max_is_spilled_whole() {
        let table = table();
        let spilled = 40_000 + u64::from(u32::MAX) - 340_125;
        assert_eq!(
            apply_exp(&table, 59, 40_000, u32::MAX, 60),
            step(60, 0, spilled, false)
        );
    }

    #[test]
    fn a_gap_in_the_table_stops_the_walk_and_keeps_the_exp() {
        let rows = [(1, 375), (2, 500), (3, 625), (5, 10_000), (6, 0)]
            .into_iter()
            .map(|(level, exp)| row(level, exp))
            .collect();
        let table = Table::from_rows("PlayerLevelExcelConfigData.json", rows).unwrap();
        assert_eq!(apply_exp(&table, 3, 0, 700, 6), step(3, 700, 0, false));
    }

    #[test]
    fn a_gain_that_crosses_the_max_total_loses_its_spill() {
        let table = table();
        let to_max = 340_125 - 40_000;
        assert_eq!(
            apply_exp(&table, 59, 40_000, to_max + 500, 60),
            step(60, 0, 500, false)
        );
        let total_at_59: u32 = EXP_7_2[..58].iter().sum();
        assert_eq!(total_at_59 + 340_125, MAX_TOTAL);
    }
}
