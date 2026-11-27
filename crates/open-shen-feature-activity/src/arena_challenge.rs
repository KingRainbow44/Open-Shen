//! Official `ArenaChallengeActivity::startArenaChallengeLevel`'s checks the activity owns.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::{WatcherId, WatcherKind, WatcherStatus, progress};
use open_shen_resources::{ArenaChallengeRow, NewActivityType, Table};
use open_shen_types::Retcode;

use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::record::Activities;

/// An arena level as the 7.2 requests name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaLevel {
    pub arena_challenge_id: u32,
    pub arena_challenge_level: u32,
}

/// Official `findOpenningActivity<ArenaChallengeActivity>`, else `ACTIVITY_CLOSE`.
pub fn opening_arena(
    world: &World,
    player: Entity,
) -> Result<(ActivityId, ActivityScheduleId), Retcode> {
    opening_of_type(world, player, NewActivityType::ArenaChallenge).ok_or(Retcode::ACTIVITY_CLOSE)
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
        normal_levels_finished(world, player, rows, schedule, level.arena_challenge_id)?;
    }

    Ok(row.gallery_id)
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
    schedule: ActivityScheduleId,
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
        let id = WatcherId::new(WatcherKind::Activity, row.watcher_id);
        let watcher = progress(world, player, id);
        if !watcher.is_some_and(|watcher| watcher.status == WatcherStatus::Finished) {
            return Err(Retcode::FAIL);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::finish;
    use open_shen_types::UnixMillis;

    use super::*;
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
    fn an_extra_level_of_an_arena_with_no_normal_level_is_not_found_config() {
        let mut harness = Harness::open(ARENA);
        harness.advance_to(UnixMillis(NOW.0 + 2 * DAY_MS));

        let refused = gallery_of(&harness, level(3, ARENA_EXTRA_LEVEL));

        assert_eq!(refused, Err(Retcode::NOT_FOUND_CONFIG));
    }
}
