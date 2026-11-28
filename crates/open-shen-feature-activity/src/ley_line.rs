//! Stygian Onslaught (plan 083): the season, the team confirm's checks and the clear records.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    LeyLineChallengeConfirmTeamReq, LeyLineChallengeDetailInfo,
    LeyLineChallengePopularAvatarNotify, LeyLineChallengeSettleNotify, LeyLineChallengeTeam,
    LeyLineChallengeTeamRecord,
};
use open_shen_resources::{
    LeyLineLevelRow, LeyLineScheduleRow, LeyLineTables, NewActivityType, Table,
};
use open_shen_types::{AvatarId, DungeonId, Retcode, TimeZone, UnixMillis};

use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::proto::{LeyLineClearBin, LeyLineDetailBin, LeyLineTeamBin};
use crate::record::{read_detail, write_detail};
use crate::send_to;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login: send_popular_avatars,
    detail,
    ..ActivityKind::base(NewActivityType::LeyLineChallenge)
};

/// The fight a confirmed team entered, kept on the dungeon's scene until it settles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeyLineFight {
    pub schedule_id: u32,
    pub difficulty: u32,
    pub teams: Vec<Vec<AvatarId>>,
}

/// End exclusive as the tower's, so a season's last listed second (09:59:59) is in no season.
pub(crate) fn current_schedule<'a>(
    rows: impl IntoIterator<Item = &'a LeyLineScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<&'a LeyLineScheduleRow> {
    rows.into_iter()
        .find(|row| row.begin_time.in_zone(zone) <= now && now < row.end_time.in_zone(zone))
}

/// The season's level of `difficulty`, by the level row's difficulty column.
pub(crate) fn level_for<'a>(
    schedule: &LeyLineScheduleRow,
    levels: &'a Table<LeyLineLevelRow>,
    difficulty: u32,
) -> Option<&'a LeyLineLevelRow> {
    let mut season = schedule
        .level_id_list
        .iter()
        .filter_map(|id| levels.get(*id));
    season.find(|level| level.difficulty == difficulty)
}

/// Each listed team non-empty, owned and without a repeated avatar; no team keeps the current one.
pub(crate) fn validate_teams(
    teams: &[Vec<AvatarId>],
    owned: impl Fn(AvatarId) -> bool,
) -> Result<(), Retcode> {
    for team in teams {
        if team.is_empty() {
            return Err(Retcode::LEY_LINE_CHALLENGE_PICK_UP_AVATAR_NUMBER_NOT_ENOUGH);
        }
        let mut seen = BTreeSet::new();
        for avatar_id in team {
            if !seen.insert(*avatar_id) {
                return Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_REPEATED);
            }
            if !owned(*avatar_id) {
                return Err(Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM);
            }
        }
    }

    Ok(())
}

/// Keeps the faster clear of its season and difficulty; true when `clear` is a new record.
pub(crate) fn record_clear(detail: &mut LeyLineDetailBin, clear: LeyLineClearBin) -> bool {
    let same = |kept: &&mut LeyLineClearBin| {
        kept.schedule_id == clear.schedule_id && kept.difficulty == clear.difficulty
    };
    match detail.best_clears.iter_mut().find(same) {
        Some(kept) if kept.cost_time_s <= clear.cost_time_s => false,
        Some(kept) => {
            *kept = clear;
            true
        }
        None => {
            detail.best_clears.push(clear);
            true
        }
    }
}

/// The team confirm's checks, then the season's first dungeon at the level's revise level.
pub fn start_ley_line(
    world: &World,
    player: Entity,
    req: &LeyLineChallengeConfirmTeamReq,
) -> Result<DungeonStart, Retcode> {
    let not_open = Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN;
    opening_of_type(world, player, NewActivityType::LeyLineChallenge).ok_or(not_open)?;
    let tables = &world.resource::<GameData>().0.activity().ley_line;
    let zone = world.resource::<DailyRules>().timezone;
    let now = world.resource::<WallClock>().now();
    let schedule = current_schedule(tables.schedules.iter(), zone, now).ok_or(not_open)?;

    // The list this server sends is always empty, so any popular avatar is a stale one.
    if !req.popular_avatar_list.is_empty() {
        return Err(Retcode::LEY_LINE_CHALLENGE_POPULAR_AVATAR_CHANGED);
    }
    let level = level_for(schedule, &tables.levels, req.difficulty)
        .ok_or(Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_NOT_OPEN)?;

    let teams = teams_of(req);
    let owned: BTreeSet<AvatarId> = avatar::ids(world, player).into_iter().collect();
    validate_teams(&teams, |avatar_id| owned.contains(&avatar_id))?;
    let dungeon_id = first_dungeon(tables, schedule).ok_or(Retcode::NOT_FOUND_CONFIG)?;

    let fight = LeyLineFight {
        schedule_id: schedule.schedule_id,
        difficulty: req.difficulty,
        teams,
    };
    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::LeyLine(fight),
        revise_level: Some(level.revise_level),
    })
}

fn teams_of(req: &LeyLineChallengeConfirmTeamReq) -> Vec<Vec<AvatarId>> {
    let team = |team: &LeyLineChallengeTeam| {
        let slots = team.slot_list.iter();
        slots.map(|slot| AvatarId(slot.avatar_id)).collect()
    };
    req.team_list.iter().map(team).collect()
}

/// Which boss runs in which of the season's dungeons is not recovered (083), so the first.
fn first_dungeon(tables: &LeyLineTables, schedule: &LeyLineScheduleRow) -> Option<DungeonId> {
    let first = schedule.dungeon_list.first()?;
    tables.dungeons.get(*first).map(|row| row.dungeon_id)
}

/// A won fight: its clear recorded, then the settle notify with its time.
pub fn fight_won(world: &mut World, player: Entity, fight: &LeyLineFight, cost_time_s: u32) {
    let opening = opening_of_type(world, player, NewActivityType::LeyLineChallenge);
    let Some((activity, _)) = opening else {
        return;
    };

    let team_bin = |team: &Vec<AvatarId>| LeyLineTeamBin {
        avatar_ids: team.iter().map(|avatar_id| avatar_id.0).collect(),
        ..LeyLineTeamBin::default()
    };
    let clear = LeyLineClearBin {
        schedule_id: fight.schedule_id,
        difficulty: fight.difficulty,
        cost_time_s,
        teams: fight.teams.iter().map(team_bin).collect(),
        cleared_at_ms: world.resource::<WallClock>().now().0,
        ..LeyLineClearBin::default()
    };
    let detail = read_detail::<LeyLineDetailBin>(world, player, activity);
    let mut detail = detail.unwrap_or_default();
    let is_new_record = record_clear(&mut detail, clear);
    write_detail(world, player, activity, &detail);

    let team_record = LeyLineChallengeTeamRecord {
        is_finished: true,
        cost_time: cost_time_s,
        ..LeyLineChallengeTeamRecord::default()
    };
    let notify = LeyLineChallengeSettleNotify {
        is_succ: true,
        is_new_record,
        difficulty: fight.difficulty,
        team_record: Some(team_record),
        ..LeyLineChallengeSettleNotify::default()
    };
    send_to(world, player, notify);
}

/// Sent empty: official draws it from every player's clears, which this server does not pool.
fn send_popular_avatars(world: &mut World, player: Entity, _: ActivityId) {
    send_to(
        world,
        player,
        LeyLineChallengePopularAvatarNotify::default(),
    );
}

/// Empty: which of the detail's record fields the page reads is not recovered (083).
fn detail(_: &World, _: Entity, _: ActivityId) -> Option<Detail> {
    let empty = LeyLineChallengeDetailInfo::default();
    Some(Detail::LeyLineChallengeDetailInfo(empty))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::LeyLineChallengeTeamSlot;
    use open_shen_resources::LocalTime;

    use super::*;
    use crate::testing::*;

    fn season(schedule_id: u32, begin: &str, end: &str) -> LeyLineScheduleRow {
        LeyLineScheduleRow {
            schedule_id,
            begin_time: LocalTime::parse(begin).unwrap(),
            end_time: LocalTime::parse(end).unwrap(),
            ..LeyLineScheduleRow::default()
        }
    }

    fn current_id(now: &str) -> Option<u32> {
        let rows = [
            season(5_269_012, "2026-09-30 10:00:00", "2026-11-11 09:59:59"),
            season(5_269_013, "2026-11-11 10:00:00", "2026-12-23 09:59:59"),
        ];
        let now = LocalTime::parse(now).unwrap().in_zone(TimeZone::default());
        current_schedule(&rows, TimeZone::default(), now).map(|row| row.schedule_id)
    }

    #[test]
    fn the_season_whose_window_holds_now_is_current() {
        assert_eq!(current_id("2026-11-28 12:00:00"), Some(5_269_013));
        assert_eq!(current_id("2026-10-15 00:00:00"), Some(5_269_012));
    }

    #[test]
    fn no_season_is_current_before_the_first_or_after_the_last() {
        assert_eq!(current_id("2026-09-30 09:59:59"), None);
        assert_eq!(current_id("2026-12-23 09:59:59"), None);
    }

    #[test]
    fn a_season_opens_on_its_begin_second_and_hands_over_on_the_next() {
        assert_eq!(current_id("2026-11-11 10:00:00"), Some(5_269_013));
        assert_eq!(current_id("2026-11-11 09:59:58"), Some(5_269_012));
        assert_eq!(current_id("2026-11-11 09:59:59"), None);
    }

    #[test]
    fn a_level_is_found_by_its_difficulty_among_the_season_levels() {
        let level = |id, difficulty| LeyLineLevelRow {
            id,
            difficulty,
            revise_level: 39,
        };
        let levels = Table::from_rows(
            "levels",
            vec![level(101_301, 1), level(101_306, 6), level(100_102, 2)],
        )
        .unwrap();
        let schedule = LeyLineScheduleRow {
            level_id_list: vec![101_301, 101_306],
            ..LeyLineScheduleRow::default()
        };

        let id = |difficulty| level_for(&schedule, &levels, difficulty).map(|level| level.id);
        assert_eq!(id(1), Some(101_301));
        assert_eq!(id(6), Some(101_306));
        assert_eq!(id(2), None);
        assert_eq!(id(7), None);
    }

    fn team(ids: &[u32]) -> Vec<AvatarId> {
        ids.iter().copied().map(AvatarId).collect()
    }

    #[test]
    fn owned_unrepeated_teams_pass_and_no_team_keeps_the_current_one() {
        let owned = |id: AvatarId| id.0 < 20;

        assert_eq!(
            validate_teams(&[team(&[1, 2]), team(&[1, 3])], owned),
            Ok(())
        );
        assert_eq!(validate_teams(&[], owned), Ok(()));
    }

    #[test]
    fn a_repeated_unowned_or_empty_team_is_refused() {
        let owned = |id: AvatarId| id.0 < 20;

        let repeated = validate_teams(&[team(&[1, 2, 1])], owned);
        assert_eq!(repeated, Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_REPEATED));
        let unowned = validate_teams(&[team(&[1, 21])], owned);
        assert_eq!(unowned, Err(Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM));
        let short = validate_teams(&[team(&[1]), team(&[])], owned);
        assert_eq!(
            short,
            Err(Retcode::LEY_LINE_CHALLENGE_PICK_UP_AVATAR_NUMBER_NOT_ENOUGH)
        );
    }

    fn clear(schedule_id: u32, difficulty: u32, cost_time_s: u32) -> LeyLineClearBin {
        LeyLineClearBin {
            schedule_id,
            difficulty,
            cost_time_s,
            ..LeyLineClearBin::default()
        }
    }

    fn best(detail: &LeyLineDetailBin) -> Vec<(u32, u32, u32)> {
        let row =
            |clear: &LeyLineClearBin| (clear.schedule_id, clear.difficulty, clear.cost_time_s);
        detail.best_clears.iter().map(row).collect()
    }

    #[test]
    fn the_first_and_any_faster_clear_are_new_records_and_a_slower_one_is_not() {
        let mut detail = LeyLineDetailBin::default();

        assert!(record_clear(&mut detail, clear(13, 1, 90)));
        assert!(!record_clear(&mut detail, clear(13, 1, 120)));
        assert!(!record_clear(&mut detail, clear(13, 1, 90)));
        assert!(record_clear(&mut detail, clear(13, 1, 60)));

        assert_eq!(best(&detail), [(13, 1, 60)]);
    }

    #[test]
    fn another_difficulty_or_season_keeps_its_own_record() {
        let mut detail = LeyLineDetailBin::default();

        record_clear(&mut detail, clear(13, 1, 60));
        assert!(record_clear(&mut detail, clear(13, 2, 120)));
        assert!(record_clear(&mut detail, clear(12, 1, 150)));

        assert_eq!(best(&detail), [(13, 1, 60), (13, 2, 120), (12, 1, 150)]);
    }

    fn confirm(
        difficulty: u32,
        teams: &[&[u32]],
        popular: &[u32],
    ) -> LeyLineChallengeConfirmTeamReq {
        let slot = |avatar_id: &u32| LeyLineChallengeTeamSlot {
            avatar_id: *avatar_id,
            ..LeyLineChallengeTeamSlot::default()
        };
        let team = |ids: &&[u32]| LeyLineChallengeTeam {
            slot_list: ids.iter().map(slot).collect(),
            ..LeyLineChallengeTeam::default()
        };
        LeyLineChallengeConfirmTeamReq {
            popular_avatar_list: popular.to_vec(),
            difficulty,
            team_list: teams.iter().map(team).collect(),
            ..LeyLineChallengeConfirmTeamReq::default()
        }
    }

    fn start(
        harness: &Harness,
        req: &LeyLineChallengeConfirmTeamReq,
    ) -> Result<DungeonStart, Retcode> {
        start_ley_line(&harness.world, harness.player, req)
    }

    #[test]
    fn a_confirm_enters_the_season_dungeon_at_the_level_revise_level() {
        let harness = Harness::open(LEY_LINE);

        let start = start(&harness, &confirm(6, &[], &[])).unwrap();

        assert_eq!(start.dungeon_id, LEY_LINE_DUNGEON);
        assert_eq!(start.revise_level, Some(109));
        let fight = LeyLineFight {
            schedule_id: LEY_LINE_SEASON,
            difficulty: 6,
            teams: Vec::new(),
        };
        assert_eq!(start.context, ActivityDungeon::LeyLine(fight));
    }

    #[test]
    fn a_confirm_is_refused_when_closed_stale_or_at_a_missing_difficulty() {
        let harness = Harness::open(LEY_LINE);
        let closed = Harness::open(BANNER);

        let refused = |harness: &Harness, req| start(harness, &req).unwrap_err();
        assert_eq!(
            refused(&closed, confirm(1, &[], &[])),
            Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN
        );
        assert_eq!(
            refused(&harness, confirm(1, &[], &[10_000_089])),
            Retcode::LEY_LINE_CHALLENGE_POPULAR_AVATAR_CHANGED
        );
        assert_eq!(
            refused(&harness, confirm(3, &[], &[])),
            Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_NOT_OPEN
        );
        assert_eq!(
            refused(&harness, confirm(1, &[&[10_000_099]], &[])),
            Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM
        );
    }

    fn won(harness: &mut Harness, difficulty: u32, cost_time_s: u32) {
        let fight = LeyLineFight {
            schedule_id: LEY_LINE_SEASON,
            difficulty,
            teams: vec![team(&[10_000_002, 10_000_003])],
        };
        let player = harness.player;
        fight_won(&mut harness.world, player, &fight, cost_time_s);
        harness.settle();
    }

    fn settles(harness: &mut Harness) -> Vec<(bool, bool, u32, u32)> {
        let row = |notify: &LeyLineChallengeSettleNotify| {
            let record = notify.team_record.clone().unwrap_or_default();
            (
                notify.is_succ,
                notify.is_new_record,
                notify.difficulty,
                record.cost_time,
            )
        };
        harness
            .sent_of::<LeyLineChallengeSettleNotify>()
            .iter()
            .map(row)
            .collect()
    }

    #[test]
    fn a_won_fight_settles_with_its_time_and_keeps_the_best_through_a_relog() {
        let mut harness = Harness::open(LEY_LINE);

        won(&mut harness, 1, 90);
        won(&mut harness, 1, 120);
        assert_eq!(
            settles(&mut harness),
            [(true, true, 1, 90), (true, false, 1, 120)]
        );
        harness.relog();
        won(&mut harness, 1, 100);

        assert_eq!(settles(&mut harness), [(true, false, 1, 100)]);
    }

    #[test]
    fn the_detail_is_empty_with_or_without_records() {
        let mut harness = Harness::open(LEY_LINE);
        let empty = Some(Detail::LeyLineChallengeDetailInfo(
            LeyLineChallengeDetailInfo::default(),
        ));
        let sent = |harness: &Harness| detail(&harness.world, harness.player, ActivityId(LEY_LINE));

        assert_eq!(sent(&harness), empty);
        won(&mut harness, 1, 90);

        assert_eq!(sent(&harness), empty);
    }
}
