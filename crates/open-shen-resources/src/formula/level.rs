use crate::area::AvatarTables;

/// Player level reached with `total_exp` gathered since level 1; at least 1, at most the last row.
pub fn player_level_for_exp(t: &AvatarTables, total_exp: u32) -> u32 {
    let mut level = 1;
    let mut remaining = total_exp;
    while let Some(row) = t.player_levels.get(level) {
        if row.exp == 0 || remaining < row.exp || !t.player_levels.contains(level + 1) {
            break;
        }
        remaining -= row.exp;
        level += 1;
    }
    level
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::player::PlayerLevelRow;
    use crate::table::Table;

    fn levels() -> AvatarTables {
        let rows = [(1, 375), (2, 500), (3, 625), (4, 0)]
            .map(|(level, exp)| PlayerLevelRow { level, exp })
            .into();
        AvatarTables {
            player_levels: Table::from_rows("levels", rows).unwrap(),
            ..AvatarTables::default()
        }
    }

    #[test]
    fn player_level_for_exp_crosses_each_threshold_exactly() {
        let tables = levels();

        assert_eq!(player_level_for_exp(&tables, 0), 1);
        assert_eq!(player_level_for_exp(&tables, 374), 1);
        assert_eq!(player_level_for_exp(&tables, 375), 2);
        assert_eq!(player_level_for_exp(&tables, 874), 2);
        assert_eq!(player_level_for_exp(&tables, 875), 3);
        assert_eq!(player_level_for_exp(&tables, 1499), 3);
        assert_eq!(player_level_for_exp(&tables, 1500), 4);
        assert_eq!(player_level_for_exp(&tables, u32::MAX), 4);
    }

    #[test]
    fn player_level_for_exp_stops_at_the_last_row_when_it_carries_exp() {
        let rows = [(1, 375), (2, 500)]
            .map(|(level, exp)| PlayerLevelRow { level, exp })
            .into();
        let tables = AvatarTables {
            player_levels: Table::from_rows("levels", rows).unwrap(),
            ..AvatarTables::default()
        };

        assert_eq!(player_level_for_exp(&tables, 875), 2);
        assert_eq!(player_level_for_exp(&tables, u32::MAX), 2);
    }

    #[test]
    fn player_level_for_exp_is_one_without_rows() {
        assert_eq!(player_level_for_exp(&AvatarTables::default(), 10_000), 1);
    }
}
