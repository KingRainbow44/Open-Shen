//! Official `GearActivity`: gear levels and the jigsaw picture that counts the quest content.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    GearActivityDetailInfo, GearActivityFinishPlayGearReq, GearActivityFinishPlayPictureReq,
    GearActivityFinishPlayPictureRsp, GearLevelData, JigsawPictureData,
};
use open_shen_resources::{GearTables, NewActivityType, WatcherTriggerType};
use open_shen_types::Retcode;
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{GearDetailBin, GearLevelBin};
use crate::quest_content::update_quest_content;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_daily_refresh: send_info,
    detail,
    ..ActivityKind::base(NewActivityType::Gear)
};

/// Official `onGearActivityFinishPlayGearReq` refuses more columns than this.
const MAX_GEAR_COLUMNS: usize = 15;

/// Official `play_start_time_` and `last_finish_time_`: never saved, as official keeps them.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GearPlay {
    /// 0 while no play runs.
    pub start_secs: u32,
    pub last_finish_secs: u32,
}

/// What `GearActivityFinishPlayGearReq` carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GearFinish {
    pub level_id: u32,
    pub is_success: bool,
    /// Every column of `gear_column_info_list`, its gear id when `has_gear` holds.
    pub columns: Vec<Option<u32>>,
}

/// Official `execAction`'s `OPEN_GEAR_STAGE`: each level `tryopenStage`, then the info.
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, levels: &[u32]) {
    let Some(mut detail) = read_detail::<GearDetailBin>(world, player, activity) else {
        return;
    };
    for &level_id in levels {
        if !try_open_level(world, player, activity, &mut detail, level_id) {
            debug!("gear {activity:?}: no level {level_id}, the open exec stops");
            write_detail(world, player, activity, &detail);
            return;
        }
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `onGearActivityStartPlayGearReq`.
pub fn start_play_gear(world: &mut World, player: Entity, level_id: u32) -> Result<(), Retcode> {
    let (activity, detail) = opening(world, player)?;
    if !rows(world).levels.contains(level_id) || !level(&detail, level_id).is_open {
        return Err(Retcode::FAIL);
    }

    let now = now_secs(world);
    start_play(world, player, now);
    debug!("gear {activity:?}: level {level_id} play started");
    Ok(())
}

/// Official `onGearActivityFinishPlayGearReq`.
pub fn finish_play_gear(
    world: &mut World,
    player: Entity,
    finish: &GearFinish,
) -> Result<(), Retcode> {
    let (activity, mut detail) = opening(world, player)?;
    let level_id = finish.level_id;
    if !rows(world).levels.contains(level_id) || !level(&detail, level_id).is_open {
        return Err(Retcode::FAIL);
    }
    let started = play(world, player).start_secs;
    if started == 0 || finish.columns.len() > MAX_GEAR_COLUMNS {
        return Err(Retcode::FAIL);
    }
    if !gears_fit(rows(world), level_id, &finish.columns) {
        return Err(Retcode::FAIL);
    }
    let now = now_secs(world);
    let last_finish = play(world, player).last_finish_secs;
    if started > now || last_finish >= now {
        return Err(Retcode::FAIL);
    }

    let duration = now - started;
    let level = level_mut(&mut detail, level_id);
    level.last_duration = duration;
    if finish.is_success {
        if !level.is_finished || duration < level.shortest_time {
            level.shortest_time = duration;
        }
        level.is_finished = true;
        finish_level(world, player, activity, &mut detail, level_id);
    }
    write_detail(world, player, activity, &detail);

    if finish.is_success {
        send_info(world, player, activity);
    }
    let ended = GearPlay {
        start_secs: 0,
        last_finish_secs: now,
    };
    world.entity_mut(player).insert(ended);
    Ok(())
}

/// `GearActivityFinishPlayGearRsp` has no command id, so the outcome is only logged.
pub(crate) fn on_finish_play_gear(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GearActivityFinishPlayGearReq,
) {
    let columns = req.gear_column_info_list.iter();
    let finish = GearFinish {
        level_id: req.level_id,
        is_success: req.is_success,
        columns: columns
            .map(|column| column.has_gear.then_some(column.gear_id))
            .collect(),
    };

    if let Err(retcode) = finish_play_gear(world, ctx.player, &finish) {
        debug!("gear level {} finish refused: {retcode:?}", req.level_id);
    }
}

/// Official `onGearActivityStartPlayPictureReq`.
pub fn start_play_picture(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let (_, detail) = opening(world, player)?;
    if !detail.picture.is_some_and(|picture| picture.is_open) {
        return Err(Retcode::FAIL);
    }

    let now = now_secs(world);
    start_play(world, player, now);
    Ok(())
}

/// Official `onGearActivityFinishPlayPictureReq`.
pub fn finish_play_picture(
    world: &mut World,
    player: Entity,
    is_success: bool,
) -> Result<(), Retcode> {
    let (activity, mut detail) = opening(world, player)?;
    let mut picture = detail.picture.unwrap_or_default();
    let started = play(world, player).start_secs;
    let now = now_secs(world);
    if !picture.is_open || started == 0 || started > now {
        return Err(Retcode::FAIL);
    }

    let duration = now - started;
    let trigger = rows(world).quest_state_trigger_id();
    let first = !picture.is_finished;
    let counted = is_success && trigger != 0;
    picture.last_duration = duration;
    if counted {
        if first || duration < picture.shortest_time {
            picture.shortest_time = duration;
        }
        picture.is_finished = true;
    }
    detail.picture = Some(picture);
    write_detail(world, player, activity, &detail);

    // Official returns here before clearing `play_start_time_`, so the play keeps running.
    if is_success && trigger == 0 {
        debug!("gear {activity:?}: the jigsaw row has no quest state trigger");
        return Err(Retcode::FAIL);
    }

    if counted {
        if first {
            update_quest_content(world, player, activity, trigger);
        }
        let kind = WatcherTriggerType::GearFinishJigsawPicture;
        watcher::report_with(world, player, kind, &(), |_, _| Some(Step::Add(1)));
        send_info(world, player, activity);
    }
    start_play(world, player, 0);
    Ok(())
}

pub(crate) fn on_finish_play_picture(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GearActivityFinishPlayPictureReq,
) -> GearActivityFinishPlayPictureRsp {
    let outcome = finish_play_picture(world, ctx.player, req.is_success);
    let retcode = outcome.err().unwrap_or(Retcode::SUCC);

    GearActivityFinishPlayPictureRsp {
        // Official echoes it only once it found an opening gear.
        is_success: req.is_success && retcode != Retcode::ACTIVITY_CLOSE,
        retcode: retcode.0,
        ..GearActivityFinishPlayPictureRsp::default()
    }
}

/// A finished level's watcher, the picture once every level is done, then the next level.
fn finish_level(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    detail: &mut GearDetailBin,
    level_id: u32,
) {
    let kind = WatcherTriggerType::GearFinishLevelId;
    watcher::report_with(world, player, kind, &level_id, level_step);

    let tables = rows(world);
    let all_finished = tables
        .levels
        .iter()
        .all(|row| level(detail, row.id).is_finished);
    let level_count = tables.levels.len();
    let picture = detail.picture.get_or_insert_default();
    if !picture.is_open && all_finished {
        picture.is_open = true;
    }
    detail.finished_level = detail.finished_level.max(level_id);
    if (level_id as usize) < level_count {
        try_open_level(world, player, activity, detail, level_id + 1);
    }
}

/// Official `GearFinishStageWatcher`: `param[0]` the level.
fn level_step(config: &WatcherConfig, level_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*level_id)).then_some(Step::Add(1))
}

/// Official `tryopenStage`; false only for a level with no row.
fn try_open_level(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &mut GearDetailBin,
    level_id: u32,
) -> bool {
    let Some(row) = rows(world).levels.get(level_id) else {
        return false;
    };
    if level(detail, level_id).is_open {
        return true;
    }

    let schedule = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
        .map(|record| record.schedule_id);
    let day = schedule.and_then(|schedule| schedule_day_index(world, schedule));
    let reached = day.is_some_and(|day| day >= row.open_day_index);
    if reached && detail.finished_level + 1 == level_id {
        level_mut(detail, level_id).is_open = true;
    }
    true
}

/// Official `findGearCntByLevelIdAndGearId` against the placed gears, each known.
fn gears_fit(tables: &GearTables, level_id: u32, columns: &[Option<u32>]) -> bool {
    let mut placed = std::collections::BTreeMap::<u32, u32>::new();
    for &gear_id in columns.iter().flatten() {
        if !tables.gears.contains(gear_id) {
            return false;
        }
        *placed.entry(gear_id).or_default() += 1;
    }

    placed
        .into_iter()
        .all(|(gear_id, count)| count <= tables.gear_count(level_id, gear_id))
}

/// Official `toClient`: every level row with its open day's begin, then the picture.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<GearDetailBin>(world, player, activity)?;
    let begin = world.get::<Activities>(player)?.get(activity)?.begin;
    let rules = *world.resource::<DailyRules>();
    let levels = rows(world).levels.iter().map(|row| {
        let state = level(&saved, row.id);
        GearLevelData {
            level_id: row.id,
            is_open: state.is_open,
            is_finished: state.is_finished,
            shortest_time: state.shortest_time,
            last_duration: state.last_duration,
            open_time: begin_secs_by_open_day(row.open_day_index, begin, rules),
            ..GearLevelData::default()
        }
    });
    let picture = saved.picture.clone().unwrap_or_default();

    Some(Detail::GearInfo(GearActivityDetailInfo {
        gear_level_data_list: levels.collect(),
        jigsaw_picture_data: Some(JigsawPictureData {
            is_open: picture.is_open,
            is_finished: picture.is_finished,
            shortest_time: picture.shortest_time,
            last_duration: picture.last_duration,
            ..JigsawPictureData::default()
        }),
        ..GearActivityDetailInfo::default()
    }))
}

/// Official's handlers answer `ACTIVITY_CLOSE` (860) when no gear is opening.
fn opening(world: &World, player: Entity) -> Result<(ActivityId, GearDetailBin), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Gear);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<GearDetailBin>(world, player, activity).unwrap_or_default();
    Ok((activity, detail))
}

fn rows(world: &World) -> &GearTables {
    &world.resource::<GameData>().0.activity().gear
}

fn now_secs(world: &World) -> u32 {
    let secs = world.resource::<WallClock>().now().as_secs();
    u32::try_from(secs).unwrap_or(u32::MAX)
}

fn play(world: &World, player: Entity) -> GearPlay {
    world.get::<GearPlay>(player).copied().unwrap_or_default()
}

/// Starts a play at `start_secs`, or ends it at 0, keeping the last finish.
fn start_play(world: &mut World, player: Entity, start_secs: u32) {
    let last_finish_secs = play(world, player).last_finish_secs;
    let started = GearPlay {
        start_secs,
        last_finish_secs,
    };
    world.entity_mut(player).insert(started);
}

/// The saved state of `level_id`, closed and unplayed when nothing is saved.
fn level(detail: &GearDetailBin, level_id: u32) -> GearLevelBin {
    let saved = detail
        .levels
        .iter()
        .find(|level| level.level_id == level_id);
    saved.cloned().unwrap_or(GearLevelBin {
        level_id,
        ..GearLevelBin::default()
    })
}

fn level_mut(detail: &mut GearDetailBin, level_id: u32) -> &mut GearLevelBin {
    let levels = &mut detail.levels;
    let at = match levels.binary_search_by_key(&level_id, |level| level.level_id) {
        Ok(at) => at,
        Err(at) => {
            let fresh = GearLevelBin {
                level_id,
                ..GearLevelBin::default()
            };
            levels.insert(at, fresh);
            at
        }
    };
    &mut levels[at]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::{ActivityInfoNotify, GearColumnInfo};
    use open_shen_resources::{GearJigsawRow, Table};
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    fn at_day(day: u64) -> Harness {
        let mut harness = Harness::open(GEAR);
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
        harness.sent();
        harness
    }

    fn open_levels(harness: &mut Harness, levels: &[u32]) {
        let player = harness.player;
        open_stages(&mut harness.world, player, ActivityId(GEAR), levels);
        harness.settle();
    }

    fn wait(harness: &mut Harness, secs: u64) {
        let now = harness.world.resource::<WallClock>().now();
        harness.advance_to(UnixMillis(now.0 + secs * 1000));
    }

    fn finish(level_id: u32, is_success: bool, gears: &[u32]) -> GearFinish {
        GearFinish {
            level_id,
            is_success,
            columns: gears.iter().map(|&gear| Some(gear)).collect(),
        }
    }

    /// Starts `level_id`, waits `secs` and finishes it with `gears` placed.
    fn play_level(
        harness: &mut Harness,
        level_id: u32,
        secs: u64,
        is_success: bool,
    ) -> Result<(), Retcode> {
        let player = harness.player;
        start_play_gear(&mut harness.world, player, level_id)?;
        wait(harness, secs);
        let finished = finish_play_gear(
            &mut harness.world,
            player,
            &finish(level_id, is_success, &[1, 2]),
        );
        harness.settle();
        finished
    }

    fn play_picture(harness: &mut Harness, secs: u64, is_success: bool) -> Result<(), Retcode> {
        let player = harness.player;
        start_play_picture(&mut harness.world, player)?;
        wait(harness, secs);
        let finished = finish_play_picture(&mut harness.world, player, is_success);
        harness.settle();
        finished
    }

    fn saved(harness: &Harness) -> GearDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(GEAR)).unwrap()
    }

    /// Each saved level as (id, open, finished, shortest, last).
    fn levels(harness: &Harness) -> Vec<(u32, bool, bool, u32, u32)> {
        let levels = saved(harness).levels.into_iter();
        levels
            .map(|level| {
                let times = (level.shortest_time, level.last_duration);
                (
                    level.level_id,
                    level.is_open,
                    level.is_finished,
                    times.0,
                    times.1,
                )
            })
            .collect()
    }

    fn infos(harness: &mut Harness) -> usize {
        harness.sent_of::<ActivityInfoNotify>().len()
    }

    #[test]
    fn the_open_stage_exec_opens_a_reached_level_after_the_finished_one() {
        let mut harness = at_day(1);

        open_levels(&mut harness, &[1, 2]);
        assert_eq!(levels(&harness), [(1, true, false, 0, 0)]);
        assert_eq!(infos(&mut harness), 1);
        open_levels(&mut harness, &[404, 2]);
        assert_eq!(infos(&mut harness), 0);

        let mut late = at_day(2);
        open_levels(&mut late, &[2]);
        assert_eq!(levels(&late), [], "level 1 is not finished");
    }

    #[test]
    fn a_finished_level_keeps_its_best_opens_the_next_and_moves_its_watcher() {
        let mut harness = at_day(2);
        open_levels(&mut harness, &[1]);
        harness.sent();

        assert_eq!(play_level(&mut harness, 1, 30, true), Ok(()));
        assert_eq!(
            levels(&harness),
            [(1, true, true, 30, 30), (2, true, false, 0, 0)]
        );
        assert_eq!(harness.watcher_cur(GEAR_LEVEL_WATCHER), 1);
        assert_eq!(infos(&mut harness), 1);
        play_level(&mut harness, 1, 50, true).unwrap();
        play_level(&mut harness, 1, 10, false).unwrap();

        assert_eq!(levels(&harness)[0], (1, true, true, 30, 10));
        assert_eq!(saved(&harness).finished_level, 1);
        assert_eq!(infos(&mut harness), 1, "a failed play sends nothing");
    }

    #[test]
    fn finishing_a_level_is_refused_by_officials_checks() {
        let mut closed = Harness::new();
        let player = closed.player;
        let refused = start_play_gear(&mut closed.world, player, 1);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = at_day(1);
        open_levels(&mut harness, &[1]);
        let player = harness.player;
        let finish_with = |harness: &mut Harness, gears: &[u32]| {
            finish_play_gear(&mut harness.world, player, &finish(1, true, gears))
        };
        assert_eq!(
            finish_with(&mut harness, &[1]),
            Err(Retcode::FAIL),
            "no play"
        );
        assert_eq!(
            start_play_gear(&mut harness.world, player, 2),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            start_play_gear(&mut harness.world, player, 404),
            Err(Retcode::FAIL)
        );
        start_play_gear(&mut harness.world, player, 1).unwrap();
        wait(&mut harness, 5);
        assert_eq!(finish_with(&mut harness, &[1; 16]), Err(Retcode::FAIL));
        assert_eq!(finish_with(&mut harness, &[9]), Err(Retcode::FAIL));
        assert_eq!(finish_with(&mut harness, &[2, 2]), Err(Retcode::FAIL));
        assert_eq!(levels(&harness), [(1, true, false, 0, 0)]);

        assert_eq!(finish_with(&mut harness, &[1, 1, 2]), Ok(()));
        start_play_gear(&mut harness.world, player, 1).unwrap();
        let twice = finish_with(&mut harness, &[1]);
        assert_eq!(twice, Err(Retcode::FAIL), "two finishes in one second");
    }

    #[test]
    fn the_last_level_opens_the_picture_and_its_first_finish_counts_the_quest_content() {
        let mut harness = at_day(2);
        open_levels(&mut harness, &[1]);
        play_level(&mut harness, 1, 30, true).unwrap();
        assert!(!saved(&harness).picture.unwrap_or_default().is_open);
        play_level(&mut harness, 2, 30, true).unwrap();
        assert!(saved(&harness).picture.unwrap_or_default().is_open);

        assert_eq!(play_picture(&mut harness, 20, true), Ok(()));
        assert_eq!(play_picture(&mut harness, 25, true), Ok(()));

        let picture = saved(&harness).picture.unwrap_or_default();
        let state = (
            picture.is_finished,
            picture.shortest_time,
            picture.last_duration,
        );
        assert_eq!(state, (true, 20, 25));
        let counts = harness.record(GEAR).quest_contents;
        assert_eq!(counts, BTreeMap::from([(GEAR_PICTURE_TRIGGER, 1)]));
        assert_eq!(harness.caught().trigger_updates.len(), 1);
        assert_eq!(harness.watcher_cur(GEAR_PICTURE_WATCHER), 1);
    }

    #[test]
    fn the_picture_is_refused_closed_or_unstarted() {
        let mut closed = Harness::new();
        let refused = play_picture(&mut closed, 1, true);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = at_day(2);
        let player = harness.player;
        assert_eq!(
            start_play_picture(&mut harness.world, player),
            Err(Retcode::FAIL)
        );
        let early = finish_play_picture(&mut harness.world, player, true);
        assert_eq!(early, Err(Retcode::FAIL));
        open_levels(&mut harness, &[1]);
        play_level(&mut harness, 1, 30, true).unwrap();
        play_level(&mut harness, 2, 30, true).unwrap();

        let unstarted = finish_play_picture(&mut harness.world, player, true);
        assert_eq!(unstarted, Err(Retcode::FAIL));
        assert!(harness.record(GEAR).quest_contents.is_empty());
    }

    #[test]
    fn the_detail_lists_every_level_and_the_picture() {
        let mut harness = at_day(1);
        open_levels(&mut harness, &[1]);
        play_level(&mut harness, 1, 30, true).unwrap();

        let detail = detail(&harness.world, harness.player, ActivityId(GEAR));

        let Some(Detail::GearInfo(info)) = detail else {
            panic!("no gear detail: {detail:?}");
        };
        let levels: Vec<_> = info
            .gear_level_data_list
            .iter()
            .map(|level| {
                (
                    level.level_id,
                    level.is_open,
                    level.is_finished,
                    level.shortest_time,
                )
            })
            .collect();
        assert_eq!(levels, [(1, true, true, 30), (2, false, false, 0)]);
        let open_times: Vec<u32> = info
            .gear_level_data_list
            .iter()
            .map(|level| level.open_time)
            .collect();
        assert!(
            open_times[0] < open_times[1],
            "level 2 opens a day later: {open_times:?}"
        );
        assert_eq!(info.jigsaw_picture_data, Some(JigsawPictureData::default()));
    }

    #[test]
    fn the_picture_request_answers_with_the_outcome() {
        let mut harness = at_day(2);
        let req = |is_success| GearActivityFinishPlayPictureReq {
            is_success,
            ..GearActivityFinishPlayPictureReq::default()
        };

        let closed: GearActivityFinishPlayPictureRsp = Harness::new().request(req(true).into());
        let refused: GearActivityFinishPlayPictureRsp = harness.request(req(true).into());
        open_levels(&mut harness, &[1]);
        play_level(&mut harness, 1, 30, true).unwrap();
        play_level(&mut harness, 2, 30, true).unwrap();
        let player = harness.player;
        start_play_picture(&mut harness.world, player).unwrap();
        wait(&mut harness, 3);
        let failed: GearActivityFinishPlayPictureRsp = harness.request(req(false).into());

        let answers = [closed, refused, failed].map(|rsp| (rsp.is_success, rsp.retcode));
        let (close, fail) = (Retcode::ACTIVITY_CLOSE.0, Retcode::FAIL.0);
        assert_eq!(answers, [(false, close), (true, fail), (false, 0)]);
    }

    #[test]
    fn a_picture_finish_without_a_trigger_id_fails_and_keeps_the_play_running() {
        let mut activity = activity_tables();
        let jigsaw = GearJigsawRow {
            id: 1,
            main_quest_id: 70_515,
            quest_state_trigger_id: 0,
        };
        activity.gear.jigsaws = Table::from_rows("gear jigsaws", vec![jigsaw]).unwrap();
        let mut pack = test_pack();
        pack.set_activity(activity);
        let mut harness = Harness::open_in(GEAR, pack);
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        open_levels(&mut harness, &[1]);
        play_level(&mut harness, 1, 30, true).unwrap();
        play_level(&mut harness, 2, 30, true).unwrap();

        assert_eq!(play_picture(&mut harness, 20, true), Err(Retcode::FAIL));

        assert_ne!(play(&harness.world, harness.player).start_secs, 0);
        assert!(!saved(&harness).picture.unwrap_or_default().is_finished);
        assert!(harness.record(GEAR).quest_contents.is_empty());
    }

    #[test]
    fn the_level_finish_request_finishes_the_started_level() {
        let mut harness = at_day(1);
        open_levels(&mut harness, &[1]);
        let player = harness.player;
        start_play_gear(&mut harness.world, player, 1).unwrap();
        wait(&mut harness, 30);
        let column = |gear_id, has_gear| GearColumnInfo {
            gear_id,
            has_gear,
            ..GearColumnInfo::default()
        };
        let req = GearActivityFinishPlayGearReq {
            level_id: 1,
            is_success: true,
            gear_column_info_list: vec![column(1, true), column(9, false), column(2, true)],
            ..GearActivityFinishPlayGearReq::default()
        };

        harness.deliver(req.into());

        assert_eq!(levels(&harness)[0], (1, true, true, 30, 30));
        assert_eq!(harness.watcher_cur(GEAR_LEVEL_WATCHER), 1);
    }
}
