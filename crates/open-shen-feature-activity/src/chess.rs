//! Official `ChessActivity` without its play: map unlocks, finished maps, exp, level and detail.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::AppliedVirtual;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::ChessActivityDetailInfo;
use open_shen_proto::game::activity_info::Detail;
use open_shen_resources::{
    ChessMapRow, ChessTables, NewActivityActionType, NewActivityType, TypeName, WatcherTriggerType,
};
use open_shen_types::{DungeonId, Retcode};
use tracing::{debug, warn};

use crate::calendar::schedule_day_index;
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::{send_coin_info, send_info};
use crate::kind::ActivityKind;
use crate::proto::ChessDetailBin;
use crate::record::{Activities, CondState, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_login,
    on_daily_refresh: send_info,
    on_exec,
    detail,
    coins,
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

/// Official `PlayerMatchComp`'s chess case and `checkMatchDungeon`: the punish window first.
pub fn check_match_dungeon(
    world: &World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Chess);
    let (activity, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<ChessDetailBin>(world, player, activity).unwrap_or_default();
    let now_s = world.resource::<WallClock>().now().as_secs();
    if now_s < u64::from(detail.punish_over_time) {
        return Err(Retcode::CHESS_IN_PUNISH_TIME);
    }

    check_enter_dungeon(world, player, activity, schedule, dungeon_id)
}

/// Official `dealPunish`, for a player leaving a chess play before its dungeon settles.
pub fn deal_punish(world: &mut World, player: Entity) {
    let Ok(activity) = opening_chess(world, player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(preview) = data.activity().chess.previews.get(activity.0) else {
        return warn!("chess {} has no preview row to punish by", activity.0);
    };
    let now_s = world.resource::<WallClock>().now().as_secs();
    let over_s = now_s.saturating_add(u64::from(preview.punish_time));

    update(world, player, activity, |detail| {
        detail.punish_over_time = u32::try_from(over_s).unwrap_or(u32::MAX);
    });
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

    update(world, player, activity, |detail| finish_map(detail, map));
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

/// Official GM `CHESS SET_LEVEL`, which also zeroes the exp.
pub fn set_level_by_gm(world: &mut World, player: Entity, level: u32) -> Result<(), Retcode> {
    let activity = opening_chess(world, player)?;
    let max_level = world.resource::<GameData>().0.activity().chess.max_level();
    if level == 0 || level > max_level {
        return Err(Retcode::FAIL);
    }

    update(world, player, activity, |detail| {
        detail.level = level;
        detail.exp = 0;
    });
    Ok(())
}

/// Official `getLevel` of the player's opening chess, for 051's chess play.
pub fn opening_level(world: &World, player: Entity) -> Option<u32> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::Chess)?;
    read_detail::<ChessDetailBin>(world, player, activity).map(|detail| detail.level)
}

/// Official settle event's tower watcher, then `ChessActivity::onDungeonSettle`'s map update.
pub fn on_dungeon_settle(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
    success: bool,
    tower_count: u32,
) {
    let Ok(activity) = opening_chess(world, player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(map) = data.activity().chess.map_of_dungeon(dungeon_id.0) else {
        return warn!("chess dungeon {} has no map row", dungeon_id.0);
    };

    if success && !map.is_teach_map {
        let kind = WatcherTriggerType::ChessDungeonSuccWithTowerCountLessOrEqual;
        let won = (map.chess_map_id, tower_count);
        watcher::report_with(world, player, kind, &won, tower_count_step);
    }

    update(world, player, activity, |detail| {
        if success {
            finish_map(detail, map);
        }
    });
}

/// Official `ChessDungeonTowerCountWatcher` on a won map: map at least p0, at most p1 towers.
fn tower_count_step(config: &WatcherConfig, &(map_id, tower_count): &(u32, u32)) -> Option<Step> {
    let within = map_id >= config.param(0)? && tower_count <= config.param(1)?;
    within.then_some(Step::Add(1))
}

/// Official's `finished_map_id_set_` insert, and the teach flag for a teach map.
fn finish_map(detail: &mut ChessDetailBin, map: &ChessMapRow) {
    if let Err(at) = detail.finished_maps.binary_search(&map.chess_map_id) {
        detail.finished_maps.insert(at, map.chess_map_id);
    }
    if map.is_teach_map {
        detail.is_teach_dungeon_finished = true;
    }
}

/// Official `addVirtualItem`'s items 129 and 130: chess exp and coins obtained while open.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, .. } = &event.kind else {
        return;
    };
    let obtained = |applied: AppliedVirtual| {
        let id = applied.item_id();
        let counts = items.iter().filter(|item| item.item_id == id);
        counts.fold(0, |sum: u32, item| sum.saturating_add(item.count))
    };
    let exp = obtained(AppliedVirtual::ChessExp);
    let coin = obtained(AppliedVirtual::ChessCoin);

    if exp > 0 {
        add_exp(world, event.player, exp);
    }
    if coin > 0 {
        add_coin(world, event.player, coin);
    }
}

/// Official `addCoin`, its `checkAddCoin` overflow refused as 9185 is.
fn add_coin(world: &mut World, player: Entity, count: u32) {
    let Ok(activity) = opening_chess(world, player) else {
        return debug!("{count} chess coins lost: no chess is open");
    };
    let mut detail = read_detail::<ChessDetailBin>(world, player, activity).unwrap_or_default();
    let Some(coin) = detail.coin.checked_add(count) else {
        return warn!(
            "{count} chess coins lost: {} held would overflow",
            detail.coin
        );
    };

    detail.coin = coin;
    write_detail(world, player, activity, &detail);
    send_coin_info(world, player, activity);
}

/// Official `fillActivityCoinInfo`.
fn coins(world: &World, player: Entity, activity: ActivityId) -> BTreeMap<u32, u32> {
    let coin = read_detail::<ChessDetailBin>(world, player, activity).map_or(0, |held| held.coin);
    BTreeMap::from([(AppliedVirtual::ChessCoin.item_id().0, coin)])
}

/// Official `addVirtualItem`'s cap by `getRemainExp`, then `addExp`.
fn add_exp(world: &mut World, player: Entity, count: u32) {
    let Some((activity, schedule)) = opening_of_type(world, player, NewActivityType::Chess) else {
        return debug!("{count} chess exp lost: no chess is open");
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().chess;
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let mut detail = read_detail::<ChessDetailBin>(world, player, activity).unwrap_or_default();
    let added = count.min(remain_exp(tables, &detail, day));
    if added == 0 {
        return debug!("{count} chess exp lost: day {day}'s limit is reached");
    }

    let old_level = detail.level;
    let levelled = level_up(tables, &mut detail, added);
    if levelled {
        let obtained = detail.daily_obtained_exp.entry(day).or_default();
        *obtained = obtained.saturating_add(added);
    }
    write_detail(world, player, activity, &detail);
    if !levelled {
        return warn!("chess level {old_level} has no row: {added} exp kept without a level-up");
    }

    if detail.level != old_level {
        let kind = WatcherTriggerType::ChessReachLevel;
        watcher::report_with(world, player, kind, &detail.level, reach_level);
    }
    send_info(world, player, activity);
}

/// Official `addExp`'s loop; false for a level with no row, which keeps the exp all the same.
fn level_up(tables: &ChessTables, detail: &mut ChessDetailBin, added: u32) -> bool {
    detail.exp = detail.exp.saturating_add(added);
    let Some(mut row) = tables.levels.get(detail.level) else {
        return false;
    };
    let max_level = tables.max_level();

    while detail.exp >= row.exp_to_next {
        if detail.level >= max_level {
            detail.exp = row.exp_to_next;
            break;
        }
        let Some(next) = tables.levels.get(detail.level + 1) else {
            warn!("chess level {} has no row past it", detail.level);
            break;
        };
        detail.level += 1;
        detail.exp -= row.exp_to_next;
        row = next;
    }

    true
}

/// Official `getRemainExp`: every day's `expUpLimit` up to `day`, less what those days took.
fn remain_exp(tables: &ChessTables, detail: &ChessDetailBin, day: u32) -> u32 {
    let mut obtained: u32 = 0;
    let mut available: u32 = 0;
    for past in 1..=day {
        let taken = detail.daily_obtained_exp.get(&past).copied().unwrap_or(0);
        obtained = obtained.saturating_add(taken);
        if let Some(row) = tables.schedules.get(past) {
            available = available.saturating_add(row.exp_up_limit);
        }
    }

    available.saturating_sub(obtained)
}

/// Official `ChessLevelWatcher`: one step for each level-up to p0 or above.
fn reach_level(config: &WatcherConfig, &level: &u32) -> Option<Step> {
    (level >= config.param(0).unwrap_or(0)).then_some(Step::Add(1))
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

/// Official `toClient`; 7.2 drops the obtained and available exp and the punish end.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<ChessDetailBin>(world, player, activity)?;
    let close_day = world.resource::<GameData>().0.activity().chess.max_day() + 1;
    let rules = *world.resource::<DailyRules>();

    Some(Detail::ChessInfo(ChessActivityDetailInfo {
        level: saved.level,
        exp: saved.exp,
        finished_map_id_list: saved.finished_maps,
        is_teach_dungeon_finished: saved.is_teach_dungeon_finished,
        content_close_time: begin_secs_by_open_day(close_day, record.begin, rules),
        is_content_closed: saved.is_content_closed,
        punish_over_time: saved.punish_over_time,
        ..ChessActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{self, ActionReason};
    use open_shen_proto::game::{ActionReasonType, ActivityCoinInfoNotify, ActivityInfoNotify};
    use open_shen_types::{ItemCount, UnixMillis};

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

    fn give_exp(harness: &mut Harness, count: u32) {
        let items = [ItemCount {
            item: AppliedVirtual::ChessExp.item_id(),
            count,
        }];
        let reason = ActionReason::new(ActionReasonType::GM);

        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();
    }

    fn level_watcher(harness: &Harness) -> u32 {
        harness.watcher_cur(CHESS_LEVEL_WATCHER)
    }

    fn level_and_exp(harness: &Harness) -> (u32, u32) {
        let info = chess_info(harness);
        (info.level, info.exp)
    }

    fn give_coins(harness: &mut Harness, count: u32) {
        let items = [ItemCount {
            item: AppliedVirtual::ChessCoin.item_id(),
            count,
        }];
        let reason = ActionReason::new(ActionReasonType::GM);

        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();
    }

    fn match_check(harness: &Harness, dungeon: DungeonId) -> Result<(), Retcode> {
        check_match_dungeon(&harness.world, harness.player, dungeon)
    }

    #[test]
    fn chess_coins_obtained_while_open_show_as_item_130() {
        let mut harness = Harness::open(CHESS);
        harness.sent();

        give_coins(&mut harness, 30);
        give_coins(&mut harness, 20);

        let coins = BTreeMap::from([(130, 50)]);
        let notifies: Vec<ActivityCoinInfoNotify> = harness.sent_of();
        assert_eq!(notifies.len(), 2);
        assert_eq!(notifies[1].activity_coin_map, coins);
        let held = coins_of(&harness);
        assert_eq!(held, coins);
        harness.relog();
        assert_eq!(coins_of(&harness), coins);
    }

    fn coins_of(harness: &Harness) -> BTreeMap<u32, u32> {
        coins(&harness.world, harness.player, ActivityId(CHESS))
    }

    #[test]
    fn chess_coins_without_an_opening_chess_are_lost() {
        let mut harness = Harness::open(CHESS);
        harness.apply_next(Vec::new());

        give_coins(&mut harness, 30);

        let saved =
            read_detail::<ChessDetailBin>(&harness.world, harness.player, ActivityId(CHESS));
        assert_eq!(saved.unwrap_or_default().coin, 0);
    }

    #[test]
    fn leaving_a_running_play_refuses_a_chess_match_for_the_punish_time() {
        let mut harness = Harness::open(CHESS);
        let player = harness.player;
        assert_eq!(match_check(&harness, CHESS_DUNGEON), Ok(()));
        let left_at = harness.world.resource::<WallClock>().now();

        deal_punish(&mut harness.world, player);

        let over_s = left_at.as_secs() + CHESS_PUNISH_S;
        assert_eq!(chess_info(&harness).punish_over_time, over_s as u32);
        let punished = Err(Retcode::CHESS_IN_PUNISH_TIME);
        assert_eq!(match_check(&harness, CHESS_DUNGEON), punished);
        harness.advance_to(UnixMillis(over_s * 1000 - 1000));
        assert_eq!(match_check(&harness, CHESS_DUNGEON), punished);
        harness.advance_to(UnixMillis(over_s * 1000));
        assert_eq!(match_check(&harness, CHESS_DUNGEON), Ok(()));
        assert_eq!(
            match_check(&harness, CHESS_FIRST_DUNGEON),
            Err(Retcode::CHESS_TEACH_MAP_UNFINISHED)
        );
    }

    #[test]
    fn a_chess_match_without_an_opening_chess_is_closed_and_punishes_nobody() {
        let mut harness = Harness::open(CHESS);
        let player = harness.player;
        harness.apply_next(Vec::new());

        deal_punish(&mut harness.world, player);

        let closed = Err(Retcode::ACTIVITY_CLOSE);
        assert_eq!(match_check(&harness, CHESS_DUNGEON), closed);
        let saved = read_detail::<ChessDetailBin>(&harness.world, player, ActivityId(CHESS));
        assert_eq!(saved.unwrap_or_default().punish_over_time, 0);
    }

    #[test]
    fn chess_exp_levels_up_and_moves_the_reach_level_mission_once_past_p0() {
        let mut harness = Harness::open(CHESS);

        give_exp(&mut harness, 400);
        assert_eq!(level_and_exp(&harness), (1, 400));
        assert_eq!(level_watcher(&harness), 0);
        give_exp(&mut harness, 200);
        assert_eq!(level_and_exp(&harness), (2, 100));
        assert_eq!(level_watcher(&harness), 1);

        give_exp(&mut harness, 100);
        assert_eq!(level_and_exp(&harness), (2, 200));
        assert_eq!(level_watcher(&harness), 1);
    }

    #[test]
    fn chess_exp_is_capped_at_the_days_limits_so_far() {
        let mut harness = Harness::open(CHESS);
        let [first_day, second_day, _] = CHESS_DAY_EXP;

        give_exp(&mut harness, 1100);
        give_exp(&mut harness, 500);
        let first_cap = first_day - CHESS_EXP_TO_NEXT[0];
        assert_eq!(level_and_exp(&harness), (2, first_cap));
        give_exp(&mut harness, 50);
        assert_eq!(level_and_exp(&harness), (2, first_cap));

        at_day(&mut harness, 2);
        give_exp(&mut harness, 300);
        assert_eq!(level_and_exp(&harness), (2, first_cap + 300));
        harness.relog();
        give_exp(&mut harness, second_day);
        assert_eq!(level_and_exp(&harness), (2, first_cap + second_day));
    }

    #[test]
    fn chess_exp_at_the_highest_level_stops_at_its_exp_to_next_and_a_gm_level_clears_it() {
        let mut harness = Harness::open(CHESS);
        let player = harness.player;
        set_level_by_gm(&mut harness.world, player, CHESS_MAX_LEVEL).unwrap();

        give_exp(&mut harness, 1200);

        let highest = CHESS_EXP_TO_NEXT[CHESS_MAX_LEVEL as usize - 1];
        assert_eq!(level_and_exp(&harness), (CHESS_MAX_LEVEL, highest));
        set_level_by_gm(&mut harness.world, player, 1).unwrap();
        assert_eq!(level_and_exp(&harness), (1, 0));
    }

    #[test]
    fn chess_exp_without_an_opening_chess_is_lost() {
        let mut harness = Harness::open(CHESS);
        harness.apply_next(Vec::new());

        give_exp(&mut harness, 600);

        let saved =
            read_detail::<ChessDetailBin>(&harness.world, harness.player, ActivityId(CHESS));
        let saved = saved.unwrap_or_default();
        assert_eq!((saved.level, saved.exp), (1, 0));
        assert!(saved.daily_obtained_exp.is_empty());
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
    fn a_won_chess_dungeon_finishes_its_map_and_a_lost_one_only_resends() {
        let mut harness = Harness::open(CHESS);
        let player = harness.player;
        harness.sent();

        on_dungeon_settle(&mut harness.world, player, CHESS_FIRST_DUNGEON, false, 0);
        harness.settle();
        let after_loss = chess_info(&harness);
        let loss_notifies = harness.sent_of::<ActivityInfoNotify>().len();
        on_dungeon_settle(&mut harness.world, player, CHESS_DUNGEON, true, 0);
        on_dungeon_settle(&mut harness.world, player, CHESS_FIRST_DUNGEON, true, 0);
        on_dungeon_settle(&mut harness.world, player, CHESS_UNMAPPED_DUNGEON, true, 0);
        harness.settle();

        assert!(after_loss.finished_map_id_list.is_empty());
        assert_eq!(loss_notifies, 1);
        let info = chess_info(&harness);
        assert_eq!(
            info.finished_map_id_list,
            [CHESS_FIRST_MAP, CHESS_TEACH_MAP]
        );
        assert!(info.is_teach_dungeon_finished);
        let mut other = Harness::open(BANNER);
        let other_player = other.player;
        other.sent();
        on_dungeon_settle(&mut other.world, other_player, CHESS_DUNGEON, true, 0);
        other.settle();
        assert!(other.sent().is_empty(), "no opening chess, nothing resent");
    }

    #[test]
    fn a_won_chess_dungeon_moves_the_tower_count_watcher_within_its_count() {
        use WatcherTriggerType as T;
        let mut harness = Harness::open(CHESS);
        let kind = T::ChessDungeonSuccWithTowerCountLessOrEqual;
        let watchers = [["1", "2"], ["2", "2"], ["1", "1"], ["0", "5"]];
        for (id, params) in (1..).zip(watchers) {
            harness.add_mission(id, kind, params);
        }
        let player = harness.player;

        on_dungeon_settle(&mut harness.world, player, CHESS_DUNGEON, true, 0);
        on_dungeon_settle(&mut harness.world, player, CHESS_FIRST_DUNGEON, false, 0);
        on_dungeon_settle(&mut harness.world, player, CHESS_FIRST_DUNGEON, true, 2);
        harness.settle();

        let moved = [1, 2, 3, 4].map(|id| harness.mission_cur(id));
        assert_eq!(moved, [1, 0, 0, 1]);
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
