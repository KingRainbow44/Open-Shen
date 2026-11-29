//! Card game PvE activity duels from the 7.2 client: the start's checks.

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
    check_affixes(challenge, &req.affix_list)?;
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

/// One affix per list, in list order, 0 for none: the 7.2 client always sends exactly that.
fn check_affixes(challenge: &GcgPveChallengeRow, affixes: &[u32]) -> Result<(), StartError> {
    if affixes.len() != challenge.affix_lists.len() {
        return Err(StartError::AffixCount(affixes.len()));
    }
    let foreign = affixes
        .iter()
        .zip(&challenge.affix_lists)
        .find(|(affix, offered)| **affix != 0 && !offered.contains(affix));
    match foreign {
        Some((affix, _)) => Err(StartError::AffixNotOffered(*affix)),
        None => Ok(()),
    }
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
    fn each_slot_takes_none_or_an_affix_of_its_own_list() {
        let sys = valid_deck_owner();

        let none_chosen = plan(&sys, &req(CHALLENGE, 60111, vec![0, 0]));
        let challenge_only = plan(&sys, &req(CHALLENGE, 60111, vec![102, 0]));
        let skill_only = plan(&sys, &req(CHALLENGE, 60111, vec![0, 100_121]));

        assert!(none_chosen.is_ok());
        assert!(challenge_only.is_ok());
        assert!(skill_only.is_ok());
    }

    #[test]
    fn an_affix_of_another_slot_or_none_a_repeat_or_a_wrong_count_is_refused() {
        let sys = valid_deck_owner();
        let start = |affixes| plan(&sys, &req(CHALLENGE, 60111, affixes));

        assert_eq!(start(vec![103, 0]), Err(StartError::AffixNotOffered(103)));
        assert_eq!(start(vec![102, 101]), Err(StartError::AffixNotOffered(101)));
        assert_eq!(
            start(vec![100_121, 101]),
            Err(StartError::AffixNotOffered(100_121))
        );
        assert_eq!(start(vec![101, 101]), Err(StartError::AffixNotOffered(101)));
        assert_eq!(start(vec![101, 100_121, 0]), Err(StartError::AffixCount(3)));
        assert_eq!(start(vec![101]), Err(StartError::AffixCount(1)));
        assert_eq!(start(Vec::new()), Err(StartError::AffixCount(0)));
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

    #[test]
    fn of_two_faults_the_earlier_check_answers() {
        let creating = PveView {
            schedule: Some(SCHEDULE),
            sys: &valid_deck_owner(),
            creating_duel: true,
        };
        let creating_start =
            |start: GCGPVEStartGameReq| plan_start(&creating, &start, &pve_tables(), &limits());

        let unknown_challenge = creating_start(req(9999, 60111, vec![0, 0]));
        let foreign_affix = creating_start(req(CHALLENGE, 60111, vec![103, 0]));
        let unknown_game = creating_start(req(CHALLENGE, 60112, vec![0, 0]));
        let game_and_affix = plan(&valid_deck_owner(), &req(CHALLENGE, 60121, vec![103, 0]));

        assert_eq!(
            unknown_challenge,
            Err(StartError::UnknownPveChallenge(9999))
        );
        assert_eq!(foreign_affix, Err(StartError::AffixNotOffered(103)));
        assert_eq!(unknown_game, Err(StartError::InDuel));
        assert_eq!(
            game_and_affix,
            Err(StartError::PveGameNotOffered(GameId(60121)))
        );
    }
}
