//! The run and its season as the client reads them.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::trial::{TrialAvatar, TrialGrant, trial_avatars};
use open_shen_player_core::avatar::{self, AvatarCore, TrialId};
use open_shen_proto::game::{
    RoleCombatAvatar, RoleCombatAvatarType, RoleCombatCard, RoleCombatCardCase, RoleCombatCardInfo,
    RoleCombatCurLevel, RoleCombatData, RoleCombatFightCase, RoleCombatLevel,
    RoleCombatLevelTarget, RoleCombatScheduleDetail, RoleCombatTeamAvatar, Uint32Pair,
};
use open_shen_resources::RoleCombatTables;
use open_shen_types::Guid;

use crate::event::{Card, CardKind, Event};
use crate::fight::level::Act;
use crate::record::SeasonRecord;
use crate::run::cast::{CastSource, Member};
use crate::run::{Run, RunState};
use crate::schedule::CurrentSeason;

/// The client's "no event picked".
const NO_EVENT: i32 = -1;

pub(crate) fn run_data(world: &World, player: Entity, run: &Run) -> RoleCombatData {
    let tables = world.resource::<GameData>().0.role_combat();
    let alternates = run.alternates.iter();
    let act = run.shown_act();

    RoleCombatData {
        state: run.state.wire(),
        coin: run.coin,
        level_id: act.level,
        cur_level: (act.level != 0).then(|| cur_level(tables, act)),
        cur_round: cur_round(run),
        won_round_count: run.won_rounds,
        is_tarot_level: act.is_tarot(),
        level_list: tarot_levels(run),
        star_round_list: run.star_rounds.clone(),
        avatar_list: alternates
            .map(|source| avatar_entry(world, player, *source))
            .collect(),
        team_avatar_list: run
            .principal
            .iter()
            .filter_map(|member| team_entry(world, player, *member))
            .collect(),
        avatar_guid_list: offer_guids(world, player, run),
        avatar_refresh_count: run.avatar_refreshes,
        card_info: Some(card_info(world, player, run)),
        build_level_list: run
            .blessing_steps(tables)
            .into_iter()
            .map(|(key, value)| Uint32Pair { key, value, ..Uint32Pair::default() })
            .collect(),
        total_build_level: run.blessing_level(tables),
        ..RoleCombatData::default()
    }
}

/// The round being fought or chosen for: the one just won until its alternate is picked.
fn cur_round(run: &Run) -> u32 {
    match run.state {
        RunState::None => 0,
        RunState::ReadySelectAvatar | RunState::WaitAllFinish | RunState::AllFinish => {
            run.won_rounds
        }
        RunState::ReadySelectCard | RunState::ReadyEnterFight => run.next_round(),
    }
}

/// The client's act list holds the arcana acts alone, each from the round that opens it.
pub(crate) fn tarot_levels(run: &Run) -> Vec<RoleCombatLevel> {
    run.tarots
        .iter()
        .map(|act| RoleCombatLevel {
            level_id: act.level,
            is_finish: act.is_won,
            is_star: act.has_star,
            ..RoleCombatLevel::default()
        })
        .collect()
}

fn cur_level(tables: &RoleCombatTables, act: Act) -> RoleCombatCurLevel {
    let level = tables.levels.get(act.level);
    let targets = level.map_or(&[][..], |level| &level.target_ids);

    RoleCombatCurLevel {
        level_id: act.level,
        coin: level.map_or(0, |level| level.coin),
        target_list: targets
            .iter()
            .map(|id| RoleCombatLevelTarget { target_id: *id, ..RoleCombatLevelTarget::default() })
            .collect(),
        ..RoleCombatCurLevel::default()
    }
}

fn card_info(world: &World, player: Entity, run: &Run) -> RoleCombatCardInfo {
    let chances = run.chances.iter().map(|id| Card::Chance(*id));
    let builds = run.builds.iter().map(|id| Card::Blessing(*id));
    let picked = run.opened().and_then(|index| i32::try_from(index).ok());

    RoleCombatCardInfo {
        selected_card_info_list: chances
            .chain(builds)
            .map(|card| card_entry(world, player, card))
            .collect(),
        case_list: (1..)
            .zip(&run.events)
            .map(|(uid, event)| card_case(world, player, run, uid, event))
            .collect(),
        refresh_count: run.event_refreshes,
        cur_case_index: picked.unwrap_or(NO_EVENT),
        ..RoleCombatCardInfo::default()
    }
}

fn card_case(
    world: &World,
    player: Entity,
    run: &Run,
    uid: u64,
    event: &Event,
) -> RoleCombatCardCase {
    let tables = world.resource::<GameData>().0.role_combat();
    let is_fight = event.kind == CardKind::Fight;
    let (candidate_count, available_count) = run.candidates(tables, event);
    // Every case needs `fight`: the client opens as many card slots as it counts candidates.
    let fight = RoleCombatFightCase {
        level_list: is_fight
            .then(|| cur_level(tables, event.act))
            .into_iter()
            .collect(),
        candidate_count,
        available_count,
        ..RoleCombatFightCase::default()
    };
    // The client takes a battle's level from its card.
    let battle = is_fight.then(|| RoleCombatCard {
        kind: CardKind::Fight as u32,
        card_id: event.act.level,
        ..RoleCombatCard::default()
    });
    let cards = event.cards.iter();

    RoleCombatCardCase {
        kind: event.kind as u32,
        quality: event.quality,
        tag_list: (event.tag != 0).then_some(event.tag).into_iter().collect(),
        uid,
        cost: run.cost(event),
        card_refresh_count: run.redraws(event),
        fight: Some(fight),
        is_tarot: event.act.is_tarot(),
        card_list: battle
            .into_iter()
            .chain(cards.map(|card| card_entry(world, player, *card)))
            .collect(),
        ..RoleCombatCardCase::default()
    }
}

pub(crate) fn card_entry(world: &World, player: Entity, card: Card) -> RoleCombatCard {
    let (kind, card_id, guid) = match card {
        Card::Avatar(source) => {
            let guid = guid_of(world, player, source).map_or(0, |guid| guid.0);

            (CardKind::Avatar, source.avatar().0, guid)
        }
        Card::Chance(id) => (CardKind::Chance, id, 0),
        Card::Blessing(id) => (CardKind::Blessing, id, 0),
    };

    RoleCombatCard {
        kind: kind as u32,
        card_id,
        avatar_guid: guid,
        ..RoleCombatCard::default()
    }
}

pub(crate) fn offer_guids(world: &World, player: Entity, run: &Run) -> Vec<u64> {
    run.offers
        .iter()
        .filter_map(|source| guid_of(world, player, *source))
        .map(|guid| guid.0)
        .collect()
}

/// An own avatar's guid, or that of the guest lent while the player is in the Theater.
pub(crate) fn guid_of(world: &World, player: Entity, source: CastSource) -> Option<Guid> {
    match source {
        CastSource::Own(avatar_id) => {
            let avatar = avatar::by_id(world, player, avatar_id)?;

            world.get::<ObjectGuid>(avatar).map(|guid| guid.0)
        }
        CastSource::Trial(trial, _) => {
            let lent = TrialAvatar {
                trial_id: TrialId(trial.0),
                grant: TrialGrant::RoleCombat,
            };

            trial_avatars(world, player)
                .into_iter()
                .find(|(_, avatar)| world.get::<TrialAvatar>(*avatar) == Some(&lent))
                .map(|(guid, _)| guid)
        }
    }
}

fn wire_type(source: CastSource) -> RoleCombatAvatarType {
    match source {
        CastSource::Own(_) => RoleCombatAvatarType::FORMAL_MIRROR,
        CastSource::Trial(..) => RoleCombatAvatarType::TRIAL_MIRROR,
    }
}

/// The team page drops an entry whose guid the client holds no avatar for.
fn team_entry(world: &World, player: Entity, member: Member) -> Option<RoleCombatTeamAvatar> {
    let guid = guid_of(world, player, member.source)?;

    Some(RoleCombatTeamAvatar {
        avatar_guid: guid.0,
        avatar_type: wire_type(member.source),
        use_time: member.used,
        ..RoleCombatTeamAvatar::default()
    })
}

fn avatar_entry(world: &World, player: Entity, source: CastSource) -> RoleCombatAvatar {
    let level = match source {
        CastSource::Own(avatar_id) => avatar::by_id(world, player, avatar_id)
            .and_then(|avatar| world.get::<AvatarCore>(avatar))
            .map_or(0, |core| core.level),
        CastSource::Trial(trial, _) => {
            let trials = &world.resource::<GameData>().0.avatar().trials;

            trials.get(trial.0).map_or(0, |row| row.level())
        }
    };

    RoleCombatAvatar {
        avatar_type: wire_type(source),
        avatar_level: level,
        avatar_id: source.avatar().0,
        ..RoleCombatAvatar::default()
    }
}

/// The season, what its best run opened and the run going.
///
/// The enter page counts down to `end_time` and reads 0 as "This event has finished".
pub(crate) fn schedule_detail(
    season: &CurrentSeason,
    record: &SeasonRecord,
    run: Option<(&Run, u32)>,
) -> RoleCombatScheduleDetail {
    let mut detail = RoleCombatScheduleDetail {
        schedule_id: season.schedule.id,
        end_time: u32::try_from(season.end.as_secs()).unwrap_or(0),
        best_round: record.best_round,
        max_round: record.best_round,
        max_difficulty_id: record.best_difficulty,
        star_count: record.medal_count,
        star_round_list: record.star_rounds.clone(),
        star_tarot_list: record.star_tarots.clone(),
        taken_medal_list: record.taken_medals.clone(),
        taken_round_list: record.taken_rounds.clone(),
        tarot_count: record.tarot_count,
        taken_tarot_round_list: record.taken_tarots.clone(),
        history_round: record.history_round,
        history_tarot_count: record.history_tarots,
        one_off_taken_list: taken_pairs(&record.taken_one_offs),
        one_off_tarot_taken_list: taken_pairs(&record.taken_one_off_tarots),
        finished_run_count: record.finished_runs,
        ..RoleCombatScheduleDetail::default()
    };

    if let Some((run, rounds)) = run {
        detail.difficulty_id = run.difficulty.0;
        detail.cur_round = cur_round(run);
        detail.run_max_round = rounds;
    }

    detail
}

/// The client reads the key alone.
fn taken_pairs(taken: &[u32]) -> Vec<Uint32Pair> {
    let pair = |key: &u32| Uint32Pair { key: *key, ..Uint32Pair::default() };

    taken.iter().map(pair).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::RoleCombatState;

    use super::*;
    use crate::run::RoleCombat;
    use crate::testing::*;

    fn data(harness: &Harness) -> RoleCombatData {
        let role_combat = harness.world.get::<RoleCombat>(harness.player).unwrap();

        run_data(
            &harness.world,
            harness.player,
            role_combat.run.as_ref().unwrap(),
        )
    }

    #[test]
    fn a_new_run_lists_its_two_casts_and_waits_for_its_events() {
        let harness = picked();

        let data = data(&harness);

        assert_eq!(data.state, RoleCombatState::READY_SELECT_CARD);
        assert_eq!(
            (data.cur_round, data.level_id, data.coin),
            (1, FIRST_LEVEL, OPENING_COIN)
        );
        let alternates: Vec<_> = data.avatar_list.iter().map(|one| one.avatar_id).collect();
        assert_eq!(alternates, [ALTERNATE.0]);
        let principal: Vec<_> = data
            .team_avatar_list
            .iter()
            .map(|one| (one.avatar_type, one.avatar_guid != 0))
            .collect();
        let expected = [
            (RoleCombatAvatarType::FORMAL_MIRROR, true),
            (RoleCombatAvatarType::TRIAL_MIRROR, true),
        ];
        assert_eq!(principal, expected);
        let cards = data.card_info.unwrap();
        assert!(cards.case_list.is_empty());
        assert_eq!(cards.cur_case_index, NO_EVENT);
    }

    #[test]
    fn every_event_carries_a_fight_and_a_battle_its_level_as_a_card() {
        let mut harness = picked();
        let act = Act { level: FIRST_LEVEL, round: 1, tarot: 0 };
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().events = vec![Event::fight(act), Event::companion()];

        let cases = data(&harness).card_info.unwrap().case_list;

        let card = &cases[0].card_list[0];
        assert_eq!((card.kind, card.card_id), (1, FIRST_LEVEL));
        let levels = &cases[0].fight.as_ref().unwrap().level_list;
        assert_eq!(levels[0].level_id, FIRST_LEVEL);
        let companion = cases[1].fight.as_ref().unwrap();
        assert_eq!(
            (companion.candidate_count, companion.available_count),
            (2, 1)
        );
        assert!(cases[1].card_list.is_empty());
    }

    #[test]
    fn the_page_before_an_act_shows_that_act_and_not_the_one_fought_last() {
        let mut harness = picked();
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        let run = role_combat.run.as_mut().unwrap();
        run.act = Act { level: FIRST_LEVEL, round: 1, tarot: 0 };
        run.next_levels = vec![SECOND_LEVEL];

        let data = data(&harness);

        assert_eq!(data.level_id, SECOND_LEVEL);
        assert_eq!(data.cur_level.unwrap().level_id, SECOND_LEVEL);
    }

    #[test]
    fn an_act_under_way_shows_its_level_coin_and_targets() {
        let harness = in_act();

        let data = data(&harness);

        assert_eq!(data.state, RoleCombatState::READY_ENTER_FIGHT);
        let level = data.cur_level.unwrap();
        assert_eq!((data.level_id, level.level_id), (FIRST_LEVEL, FIRST_LEVEL));
        assert_eq!(level.coin, LEVEL_COIN);
        let targets: Vec<_> = level.target_list.iter().map(|one| one.target_id).collect();
        assert_eq!(targets, [TIME_TARGET, KILL_TARGET, SWIRL_TARGET]);
    }

    #[test]
    fn the_round_stays_the_won_one_until_its_alternate_is_picked() {
        let mut run = run_at_start();
        run.won_rounds = 3;

        run.state = RunState::ReadySelectAvatar;
        let picking = cur_round(&run);
        run.state = RunState::ReadySelectCard;

        assert_eq!((picking, cur_round(&run)), (3, 4));
    }
}
