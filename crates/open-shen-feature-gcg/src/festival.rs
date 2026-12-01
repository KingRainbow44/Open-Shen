//! Heated Battle Mode (7.2 `GCG_FESTIVAL`): which game a festival match plays.

use open_shen_ecs::prelude::*;
use open_shen_resources::{GcgFestivalMode, GcgGameRow, GcgTables};
use open_shen_types::{ActivityScheduleId, Retcode};

use crate::model::GameId;

/// The `gameType` of Automatic Artistry's game, which names no `modeType`.
pub(crate) const AUTOMATIC_ARTISTRY: &str = "PVE_ABC";

/// Filled by the game seam; until then no Heated Battle Mode is open.
#[derive(Resource, Clone, Copy)]
pub struct GcgFestivalReads {
    /// The player's `GCG_FESTIVAL` and `GCG_AUTO_BATTLE_CARD` schedules whose modes are open.
    pub open_schedules: fn(&World, Entity) -> Vec<ActivityScheduleId>,
}

impl Default for GcgFestivalReads {
    fn default() -> Self {
        Self {
            open_schedules: |_, _| Vec::new(),
        }
    }
}

/// The game `match_id` plays for the player: 0 (the default PvP game) unless a festival names it.
pub fn match_game(world: &World, player: Entity, match_id: u32) -> Result<GameId, Retcode> {
    let reads = world
        .get_resource::<GcgFestivalReads>()
        .copied()
        .unwrap_or_default();
    let open = (reads.open_schedules)(world, player);
    let data = &world.resource::<GameData>().0;

    festival_game(data.gcg(), &open, match_id)
}

/// The 7.2 festival page sends an open schedule's `matchId`; a shared one plays the first.
fn festival_game(
    tables: &GcgTables,
    open: &[ActivityScheduleId],
    match_id: u32,
) -> Result<GameId, Retcode> {
    let named = tables.festivals.iter().any(|row| row.match_id == match_id);
    if !named {
        return Ok(GameId(0));
    }

    let mut open_rows = open
        .iter()
        .filter_map(|schedule| tables.festivals.get(schedule.0));
    let mode = open_rows
        .find(|row| row.match_id == match_id && row.mode_type.is_built())
        .map(|row| row.mode_type);
    let game = mode.and_then(|mode| mode_game_row(tables, mode));

    game.map(|game| GameId(game.id))
        .ok_or(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN)
}

/// The game a mode plays; Automatic Artistry's names no mode, only its `PVE_ABC` game type.
fn mode_game_row(tables: &GcgTables, mode: GcgFestivalMode) -> Option<&GcgGameRow> {
    let mut games = tables.games.iter();
    match mode {
        GcgFestivalMode::Abc => games.find(|game| game.game_type == AUTOMATIC_ARTISTRY),
        mode => games.find(|game| game.mode_type == mode),
    }
}

/// The game an invite naming festival mode `mode` plays: 0, the default PvP game, for no mode.
pub fn invite_game(world: &World, player: Entity, mode: u32) -> Result<GameId, Retcode> {
    let reads = world
        .get_resource::<GcgFestivalReads>()
        .copied()
        .unwrap_or_default();
    let open = (reads.open_schedules)(world, player);
    let data = &world.resource::<GameData>().0;

    mode_game(data.gcg(), &open, mode)
}

/// Agent: only a mode the host has open, and never a pick mode, which needs a draft.
fn mode_game(
    tables: &GcgTables,
    open: &[ActivityScheduleId],
    mode: u32,
) -> Result<GameId, Retcode> {
    if mode == 0 {
        return Ok(GameId(0));
    }

    let mut open_modes = open
        .iter()
        .filter_map(|schedule| tables.festivals.get(schedule.0))
        .map(|row| row.mode_type);
    let mode = open_modes.find(|open| open.number() == mode && open.is_built() && !open.is_pick());
    let game = mode.and_then(|mode| mode_game_row(tables, mode));

    game.map(|game| GameId(game.id))
        .ok_or(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgFestivalRow, Table};

    use super::*;

    const GUIDE: ActivityScheduleId = ActivityScheduleId(5_119_001);
    const PRACTICE: ActivityScheduleId = ActivityScheduleId(5_119_002);
    const REINFORCEMENTS: ActivityScheduleId = ActivityScheduleId(5_119_003);
    const TACTICAL: ActivityScheduleId = ActivityScheduleId(5_119_004);
    const SPRINTING: ActivityScheduleId = ActivityScheduleId(5_119_009);
    const ARTISTRY: ActivityScheduleId = ActivityScheduleId(5_230_001);
    const GUIDE_GAME: GameId = GameId(21);

    fn tables() -> GcgTables {
        let festival = |schedule: ActivityScheduleId, match_id, mode_type| GcgFestivalRow {
            id: schedule.0,
            match_id,
            mode_type,
            open_day: 1,
            close_day: 10,
        };
        let festivals = vec![
            festival(GUIDE, 101, GcgFestivalMode::Paimon),
            festival(PRACTICE, 102, GcgFestivalMode::CostReduction),
            festival(REINFORCEMENTS, 103, GcgFestivalMode::Fast),
            festival(TACTICAL, 104, GcgFestivalMode::Pick),
            festival(SPRINTING, 109, GcgFestivalMode::RushPick),
            festival(ARTISTRY, 116, GcgFestivalMode::Abc),
        ];
        let game = |id, mode_type| GcgGameRow {
            id,
            rule_id: 1,
            mode_type,
            ..GcgGameRow::default()
        };
        let games = vec![
            game(10, GcgFestivalMode::None),
            game(GUIDE_GAME.0, GcgFestivalMode::Paimon),
            game(22, GcgFestivalMode::CostReduction),
            game(23, GcgFestivalMode::Fast),
            game(24, GcgFestivalMode::Pick),
            game(25, GcgFestivalMode::RushPick),
            GcgGameRow {
                game_type: "PVE_ABC".to_owned(),
                ..game(26, GcgFestivalMode::None)
            },
        ];

        GcgTables {
            festivals: Table::from_rows("festivals", festivals).unwrap(),
            games: Table::from_rows("games", games).unwrap(),
            ..GcgTables::default()
        }
    }

    #[test]
    fn a_match_no_festival_names_plays_the_default_game() {
        assert_eq!(festival_game(&tables(), &[], 1), Ok(GameId(0)));
        assert_eq!(festival_game(&tables(), &[GUIDE], 1), Ok(GameId(0)));
    }

    #[test]
    fn the_open_omnipotent_guide_schedule_plays_its_mode_s_game() {
        assert_eq!(festival_game(&tables(), &[GUIDE], 101), Ok(GUIDE_GAME));
    }

    #[test]
    fn a_festival_match_of_a_schedule_that_is_not_open_is_refused() {
        let closed = Err(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN);

        assert_eq!(festival_game(&tables(), &[], 101), closed);
        assert_eq!(festival_game(&tables(), &[PRACTICE], 101), closed);
    }

    #[test]
    fn the_open_practice_and_reinforcements_schedules_play_their_modes_games() {
        assert_eq!(festival_game(&tables(), &[PRACTICE], 102), Ok(GameId(22)));
        assert_eq!(
            festival_game(&tables(), &[REINFORCEMENTS], 103),
            Ok(GameId(23))
        );
    }

    #[test]
    fn the_open_pick_schedules_play_their_modes_games() {
        assert_eq!(festival_game(&tables(), &[TACTICAL], 104), Ok(GameId(24)));
        assert_eq!(festival_game(&tables(), &[SPRINTING], 109), Ok(GameId(25)));
    }

    #[test]
    fn the_open_automatic_artistry_schedule_plays_the_pve_abc_game() {
        let artistry = GcgFestivalMode::Abc.number();

        assert_eq!(festival_game(&tables(), &[ARTISTRY], 116), Ok(GameId(26)));
        assert_eq!(mode_game(&tables(), &[ARTISTRY], artistry), Ok(GameId(26)));
    }

    #[test]
    fn with_both_activities_open_each_match_and_mode_plays_its_own_schedule_s_game() {
        let open = [GUIDE, ARTISTRY];
        let artistry = GcgFestivalMode::Abc.number();
        let guide = GcgFestivalMode::Paimon.number();

        assert_eq!(festival_game(&tables(), &open, 101), Ok(GUIDE_GAME));
        assert_eq!(festival_game(&tables(), &open, 116), Ok(GameId(26)));
        assert_eq!(mode_game(&tables(), &open, guide), Ok(GUIDE_GAME));
        assert_eq!(mode_game(&tables(), &open, artistry), Ok(GameId(26)));
    }

    #[test]
    fn an_invite_plays_the_open_schedule_s_mode_but_never_a_pick_mode() {
        let closed = Err(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN);
        let guide = GcgFestivalMode::Paimon.number();
        let sprinting = GcgFestivalMode::RushPick.number();

        assert_eq!(mode_game(&tables(), &[], 0), Ok(GameId(0)));
        assert_eq!(mode_game(&tables(), &[GUIDE], guide), Ok(GUIDE_GAME));
        assert_eq!(mode_game(&tables(), &[PRACTICE], guide), closed);
        assert_eq!(mode_game(&tables(), &[], guide), closed);
        assert_eq!(mode_game(&tables(), &[SPRINTING], sprinting), closed);
    }

    #[test]
    fn a_built_mode_no_game_plays_is_refused_as_not_open() {
        let mut tables = tables();
        tables.games = Table::from_rows("games", Vec::new()).unwrap();

        let refused = festival_game(&tables, &[GUIDE], 101);

        assert_eq!(refused, Err(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN));
    }
}
