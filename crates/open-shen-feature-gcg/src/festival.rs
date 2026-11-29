//! Heated Battle Mode (7.2 `GCG_FESTIVAL`): which game a festival match plays.

use open_shen_ecs::prelude::*;
use open_shen_resources::{GcgFestivalMode, GcgTables};
use open_shen_types::Retcode;

/// Keep in sync with multi's `duel_mode`, which refuses a game of any other rule set.
const BUILT_MODES: [GcgFestivalMode; 1] = [GcgFestivalMode::Paimon];

/// Filled by the game seam; until then no Heated Battle Mode is open.
#[derive(Resource, Clone, Copy)]
pub struct GcgFestivalReads {
    /// The schedule of the player's `GCG_FESTIVAL` activity while its mode is open.
    pub open_schedule: fn(&World, Entity) -> Option<u32>,
}

impl Default for GcgFestivalReads {
    fn default() -> Self {
        Self {
            open_schedule: |_, _| None,
        }
    }
}

/// The game `match_id` plays for the player: 0 (the default PvP game) unless a festival names it.
pub fn match_game(world: &World, player: Entity, match_id: u32) -> Result<u32, Retcode> {
    let reads = world
        .get_resource::<GcgFestivalReads>()
        .copied()
        .unwrap_or_default();
    let open = (reads.open_schedule)(world, player);
    let data = &world.resource::<GameData>().0;

    festival_game(data.gcg(), open, match_id)
}

/// The 7.2 festival page sends the open schedule's `matchId`, so another one is not open.
fn festival_game(tables: &GcgTables, open: Option<u32>, match_id: u32) -> Result<u32, Retcode> {
    let named = tables.festivals.iter().any(|row| row.match_id == match_id);
    if !named {
        return Ok(0);
    }

    let open_row = open.and_then(|schedule| tables.festivals.get(schedule));
    let mode = open_row
        .filter(|row| row.match_id == match_id && BUILT_MODES.contains(&row.mode_type))
        .map(|row| row.mode_type);
    let game = mode.and_then(|mode| tables.games.iter().find(|game| game.mode_type == mode));

    game.map(|game| game.id)
        .ok_or(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgFestivalRow, GcgGameRow, Table};

    use super::*;

    const GUIDE: u32 = 5_119_001;
    const PRACTICE: u32 = 5_119_002;
    const REINFORCEMENTS: u32 = 5_119_003;
    const GUIDE_GAME: u32 = 21;

    fn tables() -> GcgTables {
        let festival = |id, match_id, mode_type| GcgFestivalRow {
            id,
            match_id,
            mode_type,
            open_day: 1,
            close_day: 10,
        };
        let festivals = vec![
            festival(GUIDE, 101, GcgFestivalMode::Paimon),
            festival(PRACTICE, 102, GcgFestivalMode::CostReduction),
            festival(REINFORCEMENTS, 103, GcgFestivalMode::Fast),
        ];
        let game = |id, mode_type| GcgGameRow {
            id,
            rule_id: 1,
            mode_type,
            ..GcgGameRow::default()
        };
        let games = vec![
            game(10, GcgFestivalMode::None),
            game(GUIDE_GAME, GcgFestivalMode::Paimon),
            game(22, GcgFestivalMode::CostReduction),
            game(23, GcgFestivalMode::Fast),
        ];

        GcgTables {
            festivals: Table::from_rows("festivals", festivals).unwrap(),
            games: Table::from_rows("games", games).unwrap(),
            ..GcgTables::default()
        }
    }

    #[test]
    fn a_match_no_festival_names_plays_the_default_game() {
        assert_eq!(festival_game(&tables(), None, 1), Ok(0));
        assert_eq!(festival_game(&tables(), Some(GUIDE), 1), Ok(0));
    }

    #[test]
    fn the_open_omnipotent_guide_schedule_plays_its_mode_s_game() {
        assert_eq!(festival_game(&tables(), Some(GUIDE), 101), Ok(GUIDE_GAME));
    }

    #[test]
    fn a_festival_match_of_a_schedule_that_is_not_open_is_refused() {
        let closed = Err(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN);

        assert_eq!(festival_game(&tables(), None, 101), closed);
        assert_eq!(festival_game(&tables(), Some(PRACTICE), 101), closed);
    }

    #[test]
    fn a_rule_set_not_built_yet_is_refused_as_not_open() {
        let closed = Err(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN);

        assert_eq!(festival_game(&tables(), Some(PRACTICE), 102), closed);
        assert_eq!(festival_game(&tables(), Some(REINFORCEMENTS), 103), closed);
    }

    #[test]
    fn a_built_mode_no_game_plays_is_refused_as_not_open() {
        let mut tables = tables();
        tables.games = Table::from_rows("games", Vec::new()).unwrap();

        let refused = festival_game(&tables, Some(GUIDE), 101);

        assert_eq!(refused, Err(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN));
    }
}
