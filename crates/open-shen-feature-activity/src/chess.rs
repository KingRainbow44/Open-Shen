//! Official `ChessActivity` without its play: map unlocks, finished maps, level and detail.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_proto::game::ChessActivityDetailInfo;
use open_shen_proto::game::activity_info::Detail;
use open_shen_resources::{NewActivityActionType, NewActivityType, TypeName};
use open_shen_types::{DungeonId, Retcode};

use crate::calendar::schedule_day_index;
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::ChessDetailBin;
use crate::record::{Activities, CondState, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_login,
    on_daily_refresh: send_info,
    on_exec,
    detail,
    ..ActivityKind::base(NewActivityType::Chess)
};

/// Official `checkEnterDungeon`, for an opening record.
pub(crate) fn check_enter_dungeon(
    world: &World,
    player: Entity,
    activity: ActivityId,
    schedule: ActivityScheduleId,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let chess = &data.activity().chess;
    let map = chess.map_of_dungeon(dungeon_id.0).ok_or(Retcode::FAIL)?;
    let detail = read_detail::<ChessDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::ACTIVITY_CLOSE);
    }
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    if day < map.unlock_day {
        return Err(Retcode::CHESS_MAP_LOCKED);
    }

    let finished = |map_id: u32| detail.finished_maps.contains(&map_id);
    if map.is_teach_map {
        if detail.is_teach_dungeon_finished || finished(map.chess_map_id) {
            return Err(Retcode::CHESS_TEACH_MAP_FINISHED);
        }
        return Ok(());
    }
    if !detail.is_teach_dungeon_finished {
        return Err(Retcode::CHESS_TEACH_MAP_UNFINISHED);
    }
    if !finished(map.prev_map_id) {
        return Err(Retcode::CHESS_PREV_MAP_UNFINISHED);
    }

    Ok(())
}

/// Official `onEnterChessDungeonReq` and `enterChessDungeon`'s checks.
pub fn start_chess(world: &World, player: Entity, map_id: u32) -> Result<DungeonStart, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Chess);
    let (activity, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = &world.resource::<GameData>().0;
    let map = data
        .activity()
        .chess
        .maps
        .get(map_id)
        .ok_or(Retcode::FAIL)?;
    let dungeon_id = DungeonId(map.dungeon_id);
    check_enter_dungeon(world, player, activity, schedule, dungeon_id)?;

    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::Chess { map_id },
        revise_level: None,
    })
}

/// Official GM `CHESS FINISH_MAP`.
pub fn finish_map_by_gm(world: &mut World, player: Entity, map_id: u32) -> Result<(), Retcode> {
    let activity = opening_chess(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let map = data
        .activity()
        .chess
        .maps
        .get(map_id)
        .ok_or(Retcode::FAIL)?;

    update(world, player, activity, |detail| {
        if let Err(at) = detail.finished_maps.binary_search(&map_id) {
            detail.finished_maps.insert(at, map_id);
        }
        if map.is_teach_map {
            detail.is_teach_dungeon_finished = true;
        }
    });
    Ok(())
}

/// Official GM `CHESS CLEAR_FINISHED_MAP`.
pub fn clear_finished_maps_by_gm(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let activity = opening_chess(world, player)?;

    update(world, player, activity, |detail| {
        detail.finished_maps.clear();
        detail.is_teach_dungeon_finished = false;
    });
    Ok(())
}

/// Official GM `CHESS SET_LEVEL`; official also zeroes the exp, which nothing here keeps.
pub fn set_level_by_gm(world: &mut World, player: Entity, level: u32) -> Result<(), Retcode> {
    let activity = opening_chess(world, player)?;
    let max_level = world.resource::<GameData>().0.activity().chess.max_level();
    if level == 0 || level > max_level {
        return Err(Retcode::FAIL);
    }

    update(world, player, activity, |detail| detail.level = level);
    Ok(())
}

/// Official GM's -1 without an opening chess; `start_chess` answers `ACTIVITY_CLOSE`.
fn opening_chess(world: &World, player: Entity) -> Result<ActivityId, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Chess);
    opening.map(|(activity, _)| activity).ok_or(Retcode::FAIL)
}

/// Official's write then `notifyClientData`.
fn update(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    change: impl FnOnce(&mut ChessDetailBin),
) {
    let mut detail = read_detail::<ChessDetailBin>(world, player, activity).unwrap_or_default();
    change(&mut detail);
    write_detail(world, player, activity, &detail);

    send_info(world, player, activity);
}

/// Official `onStart` sets only the level: the opening execs ran with the conds before it.
fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail = read_detail::<ChessDetailBin>(world, player, activity).unwrap_or_default();
    detail.level = 1;
    write_detail(world, player, activity, &detail);
}

/// A record opened before this kind existed is at level 0, its met close exec never run.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<ChessDetailBin>(world, player, activity) else {
        return;
    };
    let closing = !detail.is_content_closed && close_cond_met(world, player, activity);
    if detail.level != 0 && !closing {
        return;
    }

    detail.level = detail.level.max(1);
    detail.is_content_closed |= closing;
    write_detail(world, player, activity, &detail);
}

fn close_cond_met(world: &World, player: Entity, activity: ActivityId) -> bool {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return false;
    };
    let conds = &world.resource::<GameData>().0.activity().conds;
    let close = TypeName::Known(NewActivityActionType::CloseChessContent);
    let met = record.conds_in(CondState::Met).into_iter();

    met.filter_map(|cond| conds.get(cond))
        .any(|row| row.meet_exec.iter().any(|exec| exec.exec_type == close))
}

/// Official `execAction`'s `CLOSE_CHESS_CONTENT`, then `closeContent`.
fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    if action != NewActivityActionType::CloseChessContent {
        return false;
    }

    let detail = read_detail::<ChessDetailBin>(world, player, activity);
    if detail.is_some_and(|detail| !detail.is_content_closed) {
        update(world, player, activity, |detail| {
            detail.is_content_closed = true;
        });
    }
    true
}

/// Official `toClient`; 7.2 has no obtained or available exp, nor the punish end.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<ChessDetailBin>(world, player, activity)?;
    let close_day = world.resource::<GameData>().0.activity().chess.max_day() + 1;
    let rules = *world.resource::<DailyRules>();

    Some(Detail::ChessInfo(ChessActivityDetailInfo {
        level: saved.level,
        finished_map_id_list: saved.finished_maps,
        is_teach_dungeon_finished: saved.is_teach_dungeon_finished,
        content_close_time: begin_secs_by_open_day(close_day, record.begin, rules),
        is_content_closed: saved.is_content_closed,
        ..ChessActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::dungeon_context::check_enter_activity_dungeon;
    use crate::testing::*;

    fn check(harness: &Harness, dungeon: DungeonId) -> Result<(), Retcode> {
        check_enter_activity_dungeon(&harness.world, harness.player, dungeon)
    }

    fn finish(harness: &mut Harness, map_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let finished = finish_map_by_gm(&mut harness.world, player, map_id);
        harness.settle();
        finished
    }

    fn chess_info(harness: &Harness) -> ChessActivityDetailInfo {
        let info = detail(&harness.world, harness.player, ActivityId(CHESS));
        match info {
            Some(Detail::ChessInfo(info)) => info,
            other => panic!("not a chess detail: {other:?}"),
        }
    }

    fn at_day(harness: &mut Harness, day: u32) {
        let days = u64::from(day - 1);
        harness.advance_to(UnixMillis(BEGIN.0 + days * DAY_MS + 3_600_000));
    }

    #[test]
    fn a_started_record_is_level_one_and_its_detail_shows_the_close_day() {
        let harness = Harness::open(CHESS);

        let info = chess_info(&harness);

        let close = begin_secs_by_open_day(CHESS_LAST_DAY + 1, BEGIN, DailyRules::default());
        assert_eq!((info.level, info.exp), (1, 0));
        assert!(info.finished_map_id_list.is_empty());
        assert!(!info.is_teach_dungeon_finished && !info.is_content_closed);
        assert_eq!(info.content_close_time, close);
    }

    #[test]
    fn the_teach_map_opens_first_and_only_once() {
        let mut harness = Harness::open(CHESS);

        assert_eq!(
            check(&harness, CHESS_FIRST_DUNGEON),
            Err(Retcode::CHESS_TEACH_MAP_UNFINISHED)
        );
        assert_eq!(check(&harness, CHESS_DUNGEON), Ok(()));
        finish(&mut harness, CHESS_TEACH_MAP).unwrap();

        assert_eq!(
            check(&harness, CHESS_DUNGEON),
            Err(Retcode::CHESS_TEACH_MAP_FINISHED)
        );
        assert_eq!(check(&harness, CHESS_FIRST_DUNGEON), Ok(()));
        assert_eq!(check(&harness, CHESS_UNMAPPED_DUNGEON), Err(Retcode::FAIL));
    }

    #[test]
    fn a_later_map_needs_its_unlock_day_and_previous_map() {
        let mut harness = Harness::open(CHESS);
        finish(&mut harness, CHESS_TEACH_MAP).unwrap();

        assert_eq!(
            check(&harness, CHESS_LATE_DUNGEON),
            Err(Retcode::CHESS_MAP_LOCKED)
        );
        at_day(&mut harness, 2);
        assert_eq!(
            check(&harness, CHESS_LATE_DUNGEON),
            Err(Retcode::CHESS_PREV_MAP_UNFINISHED)
        );
        finish(&mut harness, CHESS_FIRST_MAP).unwrap();

        assert_eq!(check(&harness, CHESS_LATE_DUNGEON), Ok(()));
    }

    #[test]
    fn the_close_exec_closes_the_content_and_every_map() {
        let mut harness = Harness::open(CHESS);
        finish(&mut harness, CHESS_TEACH_MAP).unwrap();
        finish(&mut harness, CHESS_FIRST_MAP).unwrap();
        at_day(&mut harness, CHESS_CLOSE_DAY - 1);
        assert_eq!(check(&harness, CHESS_LATE_DUNGEON), Ok(()));

        at_day(&mut harness, CHESS_CLOSE_DAY);

        assert!(chess_info(&harness).is_content_closed);
        for dungeon in [CHESS_DUNGEON, CHESS_FIRST_DUNGEON, CHESS_LATE_DUNGEON] {
            assert_eq!(check(&harness, dungeon), Err(Retcode::ACTIVITY_CLOSE));
        }
        harness.sent();
        let (player, activity) = (harness.player, ActivityId(CHESS));
        let close = NewActivityActionType::CloseChessContent;
        assert!(on_exec(&mut harness.world, player, activity, close));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn a_record_opened_on_the_close_day_starts_closed_at_level_one() {
        let mut harness = Harness::new();
        at_day(&mut harness, CHESS_CLOSE_DAY);

        harness.apply_next(vec![month(1, CHESS)]);

        let info = chess_info(&harness);
        assert!(info.is_content_closed);
        assert_eq!(info.level, 1);
        assert_eq!(check(&harness, CHESS_DUNGEON), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_record_opened_before_the_kind_logs_in_at_level_one_and_closed_once_due() {
        let mut harness = Harness::open(CHESS);
        let as_base_kind = |world: &mut World, player: Entity| {
            let mut activities = world.get_mut::<Activities>(player).unwrap();
            let record = activities.records.get_mut(&ActivityId(CHESS)).unwrap();
            record.detail.clear();
        };

        harness.relog_with(as_base_kind);
        let info = chess_info(&harness);
        assert_eq!((info.level, info.is_content_closed), (1, false));
        at_day(&mut harness, CHESS_CLOSE_DAY);
        harness.relog_with(as_base_kind);

        let info = chess_info(&harness);
        assert_eq!((info.level, info.is_content_closed), (1, true));
    }

    #[test]
    fn start_chess_needs_the_opening_activity_and_a_map_row() {
        let closed = Harness::new();
        assert_eq!(
            start_chess(&closed.world, closed.player, CHESS_TEACH_MAP),
            Err(Retcode::ACTIVITY_CLOSE)
        );
        let harness = Harness::open(CHESS);
        let start = |map_id| start_chess(&harness.world, harness.player, map_id);

        let expected = DungeonStart {
            dungeon_id: CHESS_DUNGEON,
            context: ActivityDungeon::Chess {
                map_id: CHESS_TEACH_MAP,
            },
            revise_level: None,
        };
        assert_eq!(start(CHESS_TEACH_MAP), Ok(expected));
        assert_eq!(start(404), Err(Retcode::FAIL));
        assert_eq!(
            start(CHESS_FIRST_MAP),
            Err(Retcode::CHESS_TEACH_MAP_UNFINISHED)
        );
    }

    #[test]
    fn gm_finish_and_clear_keep_the_finished_maps_and_teach_flag() {
        let mut harness = Harness::open(CHESS);

        finish(&mut harness, CHESS_TEACH_MAP).unwrap();
        finish(&mut harness, CHESS_FIRST_MAP).unwrap();
        assert_eq!(finish(&mut harness, 404), Err(Retcode::FAIL));
        harness.relog();

        let info = chess_info(&harness);
        assert_eq!(
            info.finished_map_id_list,
            [CHESS_FIRST_MAP, CHESS_TEACH_MAP]
        );
        assert!(info.is_teach_dungeon_finished);
        let player = harness.player;
        clear_finished_maps_by_gm(&mut harness.world, player).unwrap();
        let info = chess_info(&harness);
        assert!(info.finished_map_id_list.is_empty() && !info.is_teach_dungeon_finished);
        let mut other = Harness::open(BANNER);
        let other_player = other.player;
        assert_eq!(finish(&mut other, CHESS_TEACH_MAP), Err(Retcode::FAIL));
        assert_eq!(
            clear_finished_maps_by_gm(&mut other.world, other_player),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            set_level_by_gm(&mut other.world, other_player, 1),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn gm_level_is_refused_at_zero_and_above_the_highest_row() {
        let mut harness = Harness::open(CHESS);
        let player = harness.player;
        let mut set = |level| set_level_by_gm(&mut harness.world, player, level);

        assert_eq!(set(0), Err(Retcode::FAIL));
        assert_eq!(set(CHESS_MAX_LEVEL + 1), Err(Retcode::FAIL));
        assert_eq!(set(CHESS_MAX_LEVEL), Ok(()));

        assert_eq!(chess_info(&harness).level, CHESS_MAX_LEVEL);
    }
}
