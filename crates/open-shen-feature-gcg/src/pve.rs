//! Card game PvE activity duels from the 7.2 client: the start's checks (GCG-103).

use open_shen_proto::game::GCGPVEStartGameReq;
use open_shen_resources::{GcgPveChallengeRow, GcgTables};
use open_shen_types::PointId;

use crate::deck::{self, DeckLimits};
use crate::duel::{DUEL_DUNGEON, DuelPlan, StartError};
use crate::model::{BusinessType, GameId, GcgDeckSystem};

/// The player's side of a PvE start; `schedule` is the opening `GCG_PVE` activity's.
pub struct PveView<'a> {
    pub schedule: Option<u32>,
    pub sys: &'a GcgDeckSystem,
    /// A duel still being created; an active one is given up instead, as a level start does.
    pub creating_duel: bool,
}

/// A challenge of the opening schedule, one of its levels and its affixes, then the duel's deck.
pub fn plan_start(
    view: &PveView<'_>,
    req: &GCGPVEStartGameReq,
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<DuelPlan, StartError> {
    let schedule = view.schedule.ok_or(StartError::ActivityClosed)?;
    let challenge = tables.pve_challenges.get(req.level_id);
    let challenge = challenge.filter(|row| row.schedule_id == schedule);
    let challenge = challenge.ok_or(StartError::UnknownPveChallenge(req.level_id))?;

    let game_id = GameId(req.game_id);
    if !challenge
        .level_list
        .iter()
        .any(|level| level.id == req.game_id)
    {
        return Err(StartError::PveGameNotOffered(game_id));
    }
    let foreign = req
        .affix_list
        .iter()
        .find(|affix| !offers(challenge, **affix));
    if let Some(affix) = foreign {
        return Err(StartError::AffixNotOffered(*affix));
    }
    if view.creating_duel {
        return Err(StartError::InDuel);
    }

    let game = tables.games.get(req.game_id);
    let game = game.ok_or(StartError::UnknownLevel(game_id))?;
    let deck = deck::duel_deck(view.sys, game, tables, limits)?;

    Ok(DuelPlan {
        business: BusinessType::PveActivity,
        game_id,
        deck: deck.deck,
        fixed_deck: deck.fixed,
        custom_params: Vec::new(),
        dungeon_id: DUEL_DUNGEON,
        point_id: PointId(0),
        forbid_finish_challenges: Vec::new(),
    })
}

/// 0 is none chosen: the 7.2 client always sends one affix from each list.
fn offers(challenge: &GcgPveChallengeRow, affix: u32) -> bool {
    affix == 0
        || challenge
            .affix_lists
            .iter()
            .flatten()
            .any(|known| *known == affix)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgGameRow, GcgPveLevel, Table};

    use super::*;
    use crate::deck::tests::{limits, owner, tables};
    use crate::duel::tests::valid_deck_owner;

    const SCHEDULE: u32 = 5_143_001;
    const CHALLENGE: u32 = 1001;

    fn pve_tables() -> GcgTables {
        let level = |id| GcgPveLevel { id };
        let challenge = |id, schedule_id, games: [u32; 2]| GcgPveChallengeRow {
            id,
            schedule_id,
            level_list: games.into_iter().map(level).collect(),
            affix_lists: vec![vec![101, 102], vec![100_121]],
        };
        let challenges = vec![
            challenge(CHALLENGE, SCHEDULE, [60111, 60112]),
            challenge(1002, SCHEDULE + 1, [60121, 60122]),
        ];
        let game = |id| GcgGameRow {
            id,
            ..GcgGameRow::default()
        };

        GcgTables {
            pve_challenges: Table::from_rows("pve", challenges).unwrap(),
            games: Table::from_rows("games", vec![game(60111), game(60121)]).unwrap(),
            ..tables()
        }
    }

    fn req(level_id: u32, game_id: u32, affix_list: Vec<u32>) -> GCGPVEStartGameReq {
        GCGPVEStartGameReq {
            level_id,
            game_id,
            affix_list,
            ..GCGPVEStartGameReq::default()
        }
    }

    fn plan(sys: &GcgDeckSystem, req: &GCGPVEStartGameReq) -> Result<DuelPlan, StartError> {
        let view = PveView {
            schedule: Some(SCHEDULE),
            sys,
            creating_duel: false,
        };
        plan_start(&view, req, &pve_tables(), &limits())
    }

    #[test]
    fn a_level_of_an_open_challenge_starts_a_pve_activity_duel_of_its_game() {
        let start = req(CHALLENGE, 60111, vec![101, 100_121]);

        let started = plan(&valid_deck_owner(), &start).unwrap();

        assert_eq!(started.business, BusinessType::PveActivity);
        assert_eq!(started.business.wire().0, 14);
        assert_eq!(started.game_id, GameId(60111));
        assert_eq!(started.dungeon_id, DUEL_DUNGEON);
        assert!(!started.fixed_deck);
    }

    #[test]
    fn no_open_activity_answers_activity_close() {
        let view = PveView {
            schedule: None,
            sys: &valid_deck_owner(),
            creating_duel: false,
        };
        let start = req(CHALLENGE, 60111, vec![0, 0]);

        let refused = plan_start(&view, &start, &pve_tables(), &limits());

        assert_eq!(refused, Err(StartError::ActivityClosed));
        assert_eq!(
            StartError::ActivityClosed.retcode(),
            open_shen_types::Retcode::ACTIVITY_CLOSE
        );
    }

    #[test]
    fn a_challenge_of_another_schedule_or_none_is_refused() {
        let sys = valid_deck_owner();

        let other_schedule = plan(&sys, &req(1002, 60121, vec![0, 0]));
        let unknown = plan(&sys, &req(9999, 60111, vec![0, 0]));

        assert_eq!(other_schedule, Err(StartError::UnknownPveChallenge(1002)));
        assert_eq!(unknown, Err(StartError::UnknownPveChallenge(9999)));
    }

    #[test]
    fn a_game_outside_the_challenges_levels_is_refused() {
        let refused = plan(&valid_deck_owner(), &req(CHALLENGE, 60121, vec![0, 0]));

        assert_eq!(refused, Err(StartError::PveGameNotOffered(GameId(60121))));
    }

    #[test]
    fn zero_affixes_start_and_an_affix_the_challenge_lacks_is_refused() {
        let sys = valid_deck_owner();

        let none_chosen = plan(&sys, &req(CHALLENGE, 60111, vec![0, 0]));
        let foreign = plan(&sys, &req(CHALLENGE, 60111, vec![103, 0]));

        assert!(none_chosen.is_ok());
        assert_eq!(foreign, Err(StartError::AffixNotOffered(103)));
    }

    #[test]
    fn a_duel_being_created_an_unknown_game_or_no_valid_deck_is_refused() {
        let creating = PveView {
            schedule: Some(SCHEDULE),
            sys: &valid_deck_owner(),
            creating_duel: true,
        };
        let start = req(CHALLENGE, 60111, vec![0, 0]);

        let in_duel = plan_start(&creating, &start, &pve_tables(), &limits());
        let no_game = plan(&valid_deck_owner(), &req(CHALLENGE, 60112, vec![0, 0]));
        let no_deck = plan(&owner(), &start);

        assert_eq!(in_duel, Err(StartError::InDuel));
        assert_eq!(no_game, Err(StartError::UnknownLevel(GameId(60112))));
        assert_eq!(no_deck, Err(StartError::NoValidDeck));
    }
}
