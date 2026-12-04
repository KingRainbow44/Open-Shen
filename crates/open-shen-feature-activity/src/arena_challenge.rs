//! Official `ArenaChallengeActivity`'s level start checks and level finish match.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::table::{Cx, id_set};
use open_shen_player_watcher::{
    Step, WatcherConfig, WatcherId, WatcherKind, WatcherStatus, progress, report_with_cx,
};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{ArenaChallengeActivityDetailInfo, ArenaChallengeMonsterLevel};
use open_shen_resources::{
    ActivityWatcherRow, ArenaChallengeRow, NewActivityType, ResourcePack, Table, TypeName,
    WatcherTriggerType,
};
use open_shen_types::{GroupId, Retcode, SceneId};
use tracing::warn;

use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::ArenaChallengeDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::ArenaChallenge)
};

/// An arena level as the 7.2 requests name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaLevel {
    pub arena_challenge_id: u32,
    pub arena_challenge_level: u32,
}

/// Official `related_challenge_map_`'s key: where a level's challenge runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaChallengeKey {
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub index: u32,
}

/// Official `findOpenningActivity<ArenaChallengeActivity>`, else `ACTIVITY_CLOSE`.
pub fn opening_arena(
    world: &World,
    player: Entity,
) -> Result<(ActivityId, ActivityScheduleId), Retcode> {
    opening_of_type(world, player, NewActivityType::ArenaChallenge).ok_or(Retcode::ACTIVITY_CLOSE)
}

/// Whether `activity` is an `ARENA_CHALLENGE`, whose settle drops the arena gallery.
pub fn is_arena(world: &World, activity: ActivityId) -> bool {
    let rows = &world.resource::<GameData>().0.activity().activities;
    let arena = TypeName::Known(NewActivityType::ArenaChallenge);
    rows.get(activity.0)
        .is_some_and(|row| row.activity_type == arena)
}

/// The level's gallery, after official's row, open day and extra level checks.
pub fn level_gallery(
    world: &World,
    player: Entity,
    opening: (ActivityId, ActivityScheduleId),
    level: ArenaLevel,
) -> Result<u32, Retcode> {
    let (activity, schedule) = opening;
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().arena_challenges;
    let row = rows.iter().find(|row| {
        row.schedule_id == schedule.0
            && row.arena_challenge_id == level.arena_challenge_id
            && row.arena_challenge_level == level.arena_challenge_level
    });
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if data.dungeon().galleries.get(row.gallery_id).is_none() {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    let now_s = world.resource::<WallClock>().now().as_secs();
    if now_s < level_open_time(world, player, activity, level.arena_challenge_id)? {
        return Err(Retcode::FAIL);
    }
    if row.is_extra_level {
        let arena_id = level.arena_challenge_id;
        normal_levels_finished(world, player, rows, opening, arena_id)?;
    }

    Ok(row.gallery_id)
}

/// Official `findLevelByChallengeIndex`, through each level watcher's `TRIGGER_FINISH_CHALLENGE`.
pub fn level_of_challenge(
    data: &ResourcePack,
    key: ArenaChallengeKey,
) -> Option<(ActivityScheduleId, ArenaLevel)> {
    let tables = data.activity();
    let row = tables.arena_challenges.iter().find(|row| {
        let watcher = tables.watchers.get(row.watcher_id);
        watcher.and_then(finished_challenge) == Some(key)
    })?;
    let level = ArenaLevel {
        arena_challenge_id: row.arena_challenge_id,
        arena_challenge_level: row.arena_challenge_level,
    };

    Some((ActivityScheduleId(row.schedule_id), level))
}

/// Official `onChallengeFinishEvent`'s match: the challenge is a level of the opening arena.
pub fn ends_opening_level(world: &World, player: Entity, key: ArenaChallengeKey) -> bool {
    let Ok((_, schedule)) = opening_arena(world, player) else {
        return false;
    };
    let data = world.resource::<GameData>().0.clone();
    level_of_challenge(&data, key).is_some_and(|(level_schedule, _)| level_schedule == schedule)
}

/// Official `onChallengeFinishEvent`'s win: the first won level of the opening arena shows it.
pub fn level_won(world: &mut World, player: Entity, key: ArenaChallengeKey) {
    if !ends_opening_level(world, player, key) {
        return;
    }
    let Ok((activity, _)) = opening_arena(world, player) else {
        return;
    };

    let detail = read_detail::<ArenaChallengeDetailBin>(world, player, activity);
    let mut detail = detail.unwrap_or_default();
    if detail.is_finish_any_level {
        return;
    }
    detail.is_finish_any_level = true;
    write_detail(world, player, activity, &detail);

    send_info(world, player, activity);
}

/// Official `FinishAllArenaChallengeWatcherInScheduleWatcher`, on a won level of the opening arena.
pub fn report_level_won(world: &mut World, player: Entity, key: ArenaChallengeKey) {
    let Ok((_, opening)) = opening_arena(world, player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some((schedule, _)) = level_of_challenge(&data, key) else {
        return;
    };
    if schedule != opening {
        return warn!(
            "won arena level of schedule {} outside the opening {}",
            schedule.0, opening.0
        );
    }

    let kind = WatcherTriggerType::FinishAllArenaChallengeWatcherInSchedule;
    report_with_cx(world, player, kind, &schedule, all_watchers_finished_step);
}

/// p0 the schedule, p1 its watchers; an empty p1 means every level row of the schedule.
fn all_watchers_finished_step(
    cx: &Cx,
    config: &WatcherConfig,
    schedule: &ActivityScheduleId,
) -> Option<Step> {
    if config.param(0) != Some(schedule.0) {
        return None;
    }
    let mut watchers = id_set(config, 1);
    if watchers.is_empty() {
        watchers = level_watchers(&cx.world.resource::<GameData>().0, *schedule);
    }
    // Official logs a schedule with no level row and moves nothing.
    if watchers.is_empty() {
        return None;
    }

    let (activity, _) = opening_arena(cx.world, cx.player).ok()?;
    let finished = |id| level_finished(cx.world, cx.player, activity, id);

    watchers.into_iter().all(finished).then_some(Step::Add(1))
}

/// Official `isWatcherFinished`; a live finished one counts too, its own event still queued.
fn level_finished(world: &World, player: Entity, activity: ActivityId, id: u32) -> bool {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    if record.is_some_and(|record| record.is_watcher_finished(id)) {
        return true;
    }

    let live = progress(world, player, WatcherId::new(WatcherKind::Activity, id));
    live.is_some_and(|watcher| watcher.status == WatcherStatus::Finished)
}

fn level_watchers(data: &ResourcePack, schedule: ActivityScheduleId) -> Vec<u32> {
    let rows = &data.activity().arena_challenges;
    let of_schedule = rows.iter().filter(|row| row.schedule_id == schedule.0);
    of_schedule.map(|row| row.watcher_id).collect()
}

/// Official's config check keeps only an outdoor finish: no dungeon and no challenge id.
fn finished_challenge(watcher: &ActivityWatcherRow) -> Option<ArenaChallengeKey> {
    let finish = TypeName::Known(WatcherTriggerType::FinishChallenge);
    if watcher.trigger_config.trigger != finish {
        return None;
    }

    let config = WatcherConfig::new(&watcher.trigger_config, watcher.progress);
    let [0, group_id, 0] = id_set(&config, 0)[..] else {
        return None;
    };

    Some(ArenaChallengeKey {
        scene_id: SceneId(config.param(1)?),
        group_id: GroupId(group_id),
        index: config.param(2)?,
    })
}

/// Official `toClient`: the schedule's normal levels, each arena's open time, the first win.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let (schedule, world_level) = (record.schedule_id, record.start_world_level);
    let saved = read_detail::<ArenaChallengeDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();

    let mut rows: Vec<_> = data
        .activity()
        .arena_challenges
        .iter()
        .filter(|row| row.schedule_id == schedule.0)
        .collect();
    rows.sort_by_key(|row| (row.arena_challenge_id, row.arena_challenge_level));

    let mut detail = ArenaChallengeActivityDetailInfo {
        world_level,
        is_finish_any_level: saved.is_finish_any_level,
        ..ArenaChallengeActivityDetailInfo::default()
    };
    for row in rows {
        let arena_id = row.arena_challenge_id;
        let open_s = level_open_time(world, player, activity, arena_id).ok()?;
        let open_s = u32::try_from(open_s).unwrap_or(u32::MAX);
        detail.level_open_time_map.insert(arena_id, open_s);
        if !row.is_extra_level {
            detail.level_list.push(ArenaChallengeMonsterLevel {
                arena_challenge_id: arena_id,
                arena_challenge_level: row.arena_challenge_level,
                ..ArenaChallengeMonsterLevel::default()
            });
        }
    }

    Some(Detail::ArenaChallengeInfo(detail))
}

/// Official `getLevelOpenTime`: the schedule's begin by open day, the arena id being the day.
fn level_open_time(
    world: &World,
    player: Entity,
    activity: ActivityId,
    arena_challenge_id: u32,
) -> Result<u64, Retcode> {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let begin = record.ok_or(Retcode::ACTIVITY_CLOSE)?.begin;
    let rules = *world.resource::<DailyRules>();

    Ok(begin_secs_by_open_day(arena_challenge_id, begin, rules).into())
}

/// Official `findNormalChallengeWatcherList`, each of them finished.
fn normal_levels_finished(
    world: &World,
    player: Entity,
    rows: &Table<ArenaChallengeRow>,
    (activity, schedule): (ActivityId, ActivityScheduleId),
    arena_challenge_id: u32,
) -> Result<(), Retcode> {
    let mut normal = rows
        .iter()
        .filter(|row| {
            row.schedule_id == schedule.0
                && row.arena_challenge_id == arena_challenge_id
                && !row.is_extra_level
        })
        .peekable();
    if normal.peek().is_none() {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    for row in normal {
        if !level_finished(world, player, activity, row.watcher_id) {
            return Err(Retcode::FAIL);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{add, finish};
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn level(arena_challenge_id: u32, arena_challenge_level: u32) -> ArenaLevel {
        ArenaLevel {
            arena_challenge_id,
            arena_challenge_level,
        }
    }

    fn gallery_of(harness: &Harness, level: ArenaLevel) -> Result<u32, Retcode> {
        let opening = opening_arena(&harness.world, harness.player)?;
        level_gallery(&harness.world, harness.player, opening, level)
    }

    #[test]
    fn an_arena_activity_not_opening_refuses_with_activity_close() {
        let harness = Harness::new();

        let refused = gallery_of(&harness, level(1, 1));

        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_normal_level_of_an_open_arena_answers_its_gallery() {
        let harness = Harness::open(ARENA);

        assert_eq!(gallery_of(&harness, level(1, 1)), Ok(ARENA_GALLERY));
        assert_eq!(gallery_of(&harness, level(1, 2)), Ok(ARENA_GALLERY));
    }

    #[test]
    fn a_level_without_its_row_or_gallery_is_not_found_config() {
        let harness = Harness::open(ARENA);

        let not_found = Err(Retcode::NOT_FOUND_CONFIG);
        assert_eq!(gallery_of(&harness, level(1, 9)), not_found);
        assert_eq!(
            gallery_of(&harness, level(1, ARENA_OTHER_SCHEDULE_LEVEL)),
            not_found
        );
        assert_eq!(
            gallery_of(&harness, level(1, ARENA_NO_GALLERY_LEVEL)),
            not_found
        );
    }

    #[test]
    fn an_arena_opens_on_the_day_its_id_names() {
        let mut harness = Harness::open(ARENA);

        assert_eq!(gallery_of(&harness, level(2, 1)), Err(Retcode::FAIL));
        harness.advance_to(UnixMillis(NOW.0 + DAY_MS));

        assert_eq!(gallery_of(&harness, level(2, 1)), Ok(ARENA_SECOND_GALLERY));
    }

    #[test]
    fn an_extra_level_waits_for_every_normal_level_watcher_of_its_arena() {
        let mut harness = Harness::open(ARENA);
        let extra = level(1, ARENA_EXTRA_LEVEL);

        assert_eq!(gallery_of(&harness, extra), Err(Retcode::FAIL));
        let [first, second] = ARENA_NORMAL_WATCHERS.map(|id| WatcherId {
            kind: WatcherKind::Activity,
            id,
        });
        finish(&mut harness.world, harness.player, first);
        assert_eq!(gallery_of(&harness, extra), Err(Retcode::FAIL));
        finish(&mut harness.world, harness.player, second);

        assert_eq!(gallery_of(&harness, extra), Ok(ARENA_EXTRA_GALLERY));
    }

    #[test]
    fn an_extra_level_opens_once_its_normal_level_watchers_finished_and_were_deleted() {
        let mut harness = Harness::open(ARENA);
        let extra = level(1, ARENA_EXTRA_LEVEL);

        finish_levels(&mut harness, &ARENA_NORMAL_WATCHERS);
        harness.settle();

        let live = WatcherId::new(WatcherKind::Activity, ARENA_NORMAL_WATCHERS[0]);
        assert!(progress(&harness.world, harness.player, live).is_none());
        assert_eq!(gallery_of(&harness, extra), Ok(ARENA_EXTRA_GALLERY));
    }

    fn arena_key(group_id: GroupId, index: u32) -> ArenaChallengeKey {
        ArenaChallengeKey {
            scene_id: SceneId(3),
            group_id,
            index,
        }
    }

    #[test]
    fn a_challenge_maps_to_the_level_whose_watcher_finishes_it() {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let level_of = |key| level_of_challenge(&data, key);

        let second = level_of(arena_key(ARENA_GROUP, ARENA_INDEXES[1]));
        let other_schedule = level_of(arena_key(ARENA_GROUP, ARENA_OTHER_SCHEDULE_INDEX));

        assert_eq!(second, Some((ActivityScheduleId(1), level(1, 2))));
        let third = level(1, ARENA_OTHER_SCHEDULE_LEVEL);
        assert_eq!(other_schedule, Some((ActivityScheduleId(2), third)));
        let elsewhere = ArenaChallengeKey {
            scene_id: SceneId(5),
            ..arena_key(ARENA_GROUP, ARENA_INDEXES[0])
        };
        assert_eq!(level_of(elsewhere), None);
        assert_eq!(level_of(arena_key(GroupId(1), ARENA_INDEXES[0])), None);
        assert_eq!(level_of(arena_key(ARENA_GROUP, 999)), None);
    }

    #[test]
    fn only_a_level_of_the_opening_arenas_schedule_ends_it() {
        let closed = Harness::new();
        let open = Harness::open(ARENA);
        let ends = |harness: &Harness, index| {
            ends_opening_level(
                &harness.world,
                harness.player,
                arena_key(ARENA_GROUP, index),
            )
        };

        assert!(!ends(&closed, ARENA_INDEXES[0]));
        assert!(ends(&open, ARENA_INDEXES[0]));
        assert!(!ends(&open, ARENA_OTHER_SCHEDULE_INDEX));
        assert!(!ends(&open, 999));
    }

    #[test]
    fn an_extra_level_of_an_arena_with_no_normal_level_is_not_found_config() {
        let mut harness = Harness::open(ARENA);
        harness.advance_to(UnixMillis(NOW.0 + 2 * DAY_MS));

        let refused = gallery_of(&harness, level(3, ARENA_EXTRA_LEVEL));

        assert_eq!(refused, Err(Retcode::NOT_FOUND_CONFIG));
    }

    fn add_watcher(harness: &mut Harness, id: WatcherId, params: [&str; 2]) {
        let trigger = WatcherTriggerType::FinishAllArenaChallengeWatcherInSchedule;
        let config = WatcherConfig {
            trigger: TypeName::Known(trigger),
            params: [params[0], params[1], "", "", ""].map(Box::from),
            progress: 1,
        };
        add(&mut harness.world, harness.player, id, &config);
    }

    fn add_mission(harness: &mut Harness, id: u32, params: [&str; 2]) -> WatcherId {
        let id = WatcherId::new(WatcherKind::BattlePass, id);
        add_watcher(harness, id, params);
        id
    }

    fn finish_levels(harness: &mut Harness, watchers: &[u32]) {
        for &id in watchers {
            let id = WatcherId::new(WatcherKind::Activity, id);
            finish(&mut harness.world, harness.player, id);
        }
    }

    fn mission_cur(harness: &Harness, id: WatcherId) -> u32 {
        let mission = progress(&harness.world, harness.player, id);
        mission.map_or(0, |mission| mission.cur)
    }

    #[test]
    fn a_won_level_completes_the_schedule_mission_once_its_listed_watchers_are_finished() {
        let mut harness = Harness::open(ARENA);
        let listed = add_mission(&mut harness, 75_708, ["1", "1503401,1503402"]);
        let other_schedule = add_mission(&mut harness, 76_509, ["2", "1503401,1503402"]);
        let won = arena_key(ARENA_GROUP, ARENA_INDEXES[0]);

        finish_levels(&mut harness, &ARENA_NORMAL_WATCHERS[..1]);
        report_level_won(&mut harness.world, harness.player, won);
        assert_eq!(mission_cur(&harness, listed), 0);
        finish_levels(&mut harness, &ARENA_NORMAL_WATCHERS[1..]);
        report_level_won(&mut harness.world, harness.player, won);

        assert_eq!(mission_cur(&harness, listed), 1);
        assert_eq!(mission_cur(&harness, other_schedule), 0);
    }

    #[test]
    fn a_level_deleted_at_its_finish_and_one_still_queued_both_count_for_the_mission() {
        let mut harness = Harness::open(ARENA);
        let listed = add_mission(&mut harness, 75_708, ["1", "1503401,1503402"]);
        let won = arena_key(ARENA_GROUP, ARENA_INDEXES[1]);
        finish_levels(&mut harness, &ARENA_NORMAL_WATCHERS[..1]);
        harness.settle();

        finish_levels(&mut harness, &ARENA_NORMAL_WATCHERS[1..]);
        report_level_won(&mut harness.world, harness.player, won);

        assert_eq!(mission_cur(&harness, listed), 1);
    }

    #[test]
    fn an_empty_list_waits_for_every_level_of_the_schedule() {
        let mut harness = Harness::open(ARENA);
        let every_level = add_mission(&mut harness, 75_404, ["1", ""]);
        let won = arena_key(ARENA_GROUP, ARENA_INDEXES[1]);
        let rest = [1_503_403, 1_503_404, 1_503_406, 1_503_407];
        for id in rest {
            add_watcher(
                &mut harness,
                WatcherId::new(WatcherKind::Activity, id),
                ["9", ""],
            );
        }

        finish_levels(&mut harness, &ARENA_NORMAL_WATCHERS);
        report_level_won(&mut harness.world, harness.player, won);
        assert_eq!(mission_cur(&harness, every_level), 0);
        finish_levels(&mut harness, &rest);
        report_level_won(&mut harness.world, harness.player, won);

        assert_eq!(mission_cur(&harness, every_level), 1);
    }

    #[test]
    fn a_level_of_another_schedule_or_a_closed_arena_moves_no_mission() {
        let mut closed = Harness::new();
        let mut open = Harness::open(ARENA);
        let closed_mission = add_mission(&mut closed, 75_708, ["1", "1503401"]);
        let open_mission = add_mission(&mut open, 75_708, ["1", "1503401"]);
        finish_levels(&mut closed, &ARENA_NORMAL_WATCHERS[..1]);
        finish_levels(&mut open, &ARENA_NORMAL_WATCHERS[..1]);

        let won = arena_key(ARENA_GROUP, ARENA_INDEXES[0]);
        report_level_won(&mut closed.world, closed.player, won);
        let other_schedule = arena_key(ARENA_GROUP, ARENA_OTHER_SCHEDULE_INDEX);
        report_level_won(&mut open.world, open.player, other_schedule);

        assert_eq!(mission_cur(&closed, closed_mission), 0);
        assert_eq!(mission_cur(&open, open_mission), 0);
    }

    fn shown(harness: &Harness) -> ArenaChallengeActivityDetailInfo {
        let info = activity_info(&harness.world, harness.player, ActivityId(ARENA)).unwrap();
        match info.detail {
            Some(Detail::ArenaChallengeInfo(detail)) => detail,
            other => panic!("an arena challenge detail, not {other:?}"),
        }
    }

    #[test]
    fn the_detail_lists_the_schedules_normal_levels_and_each_arenas_open_time() {
        let harness = Harness::open(ARENA);
        let record = harness.record(ARENA);

        let shown = shown(&harness);

        let levels: Vec<_> = shown
            .level_list
            .iter()
            .map(|level| (level.arena_challenge_id, level.arena_challenge_level))
            .collect();
        assert_eq!(levels, [(1, 1), (1, 2), (2, 1)]);
        let opens = &shown.level_open_time_map;
        assert_eq!(opens.keys().copied().collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(u64::from(opens[&1]), record.begin.as_secs());
        assert_eq!(opens[&3] - opens[&2], 86_400);
        assert_eq!(shown.world_level, record.start_world_level);
        assert!(!shown.is_finish_any_level);
    }

    #[test]
    fn the_first_won_level_of_the_opening_arena_shows_a_finished_level_once() {
        let mut harness = Harness::open(ARENA);
        let other_schedule = arena_key(ARENA_GROUP, ARENA_OTHER_SCHEDULE_INDEX);
        level_won(&mut harness.world, harness.player, other_schedule);
        assert!(!shown(&harness).is_finish_any_level);
        harness.sent_of::<ActivityInfoNotify>();

        let won = arena_key(ARENA_GROUP, ARENA_INDEXES[0]);
        level_won(&mut harness.world, harness.player, won);
        level_won(&mut harness.world, harness.player, won);

        assert!(shown(&harness).is_finish_any_level);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
    }

    #[test]
    fn a_finished_level_survives_a_relog() {
        let mut harness = Harness::open(ARENA);
        let won = arena_key(ARENA_GROUP, ARENA_INDEXES[1]);
        level_won(&mut harness.world, harness.player, won);

        harness.relog();

        assert!(shown(&harness).is_finish_any_level);
    }
}
