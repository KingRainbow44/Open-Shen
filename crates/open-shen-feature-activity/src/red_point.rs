//! Official `PlayerH5ActivityComp`'s red points: the ops table's dots, shown and hidden on time.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::{RedPointData, UpdateRedPointNotify};
use open_shen_resources::{RedPointConfigRow, Table};
use open_shen_types::{TimeZone, UnixMillis};
use tracing::warn;

use crate::send_to;

/// Official `trySetUpRedPointTimer` arms no timer for a change a day or more away.
const TIMER_HORIZON: Duration = Duration::from_secs(86_400);

/// Runtime only: official `last_check_red_point_time_`, set at login.
#[derive(Component, Clone, Copy, Debug)]
struct LastCheck(UnixMillis);

/// Runtime only: official `notify_red_point_timer_`.
#[derive(Component)]
struct RedPointTimer(TimerId);

pub(crate) fn register(r: &mut Registrar) {
    r.on_player(PlayerPhase::Login, on_login);
    r.on_event::<PlayerEvent>(on_player_event);
}

/// Official `onLogin`: the check starts now and sends nothing.
fn on_login(world: &mut World, player: Entity) {
    let now = world.resource::<WallClock>().now();
    world.entity_mut(player).insert(LastCheck(now));
    rearm(world, player, now);
}

fn on_timer(world: &mut World, fired: Fired) {
    refresh(world, fired.owner);
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::DailyRefresh { .. } => refresh(world, event.player),
        PlayerEventKind::LevelUp { old, new } => on_level_up(world, event.player, old, new),
        _ => {}
    }
}

/// Official `refreshRedPoint`; nothing before the login's check.
fn refresh(world: &mut World, player: Entity) {
    let Some(&LastCheck(last)) = world.get::<LastCheck>(player) else {
        return;
    };
    let now = world.resource::<WallClock>().now();
    let zone = world.resource::<DailyRules>().timezone;
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().h5.red_points;

    let points: Vec<RedPointData> = changes_between(rows, last, now, zone)
        .into_iter()
        .filter_map(|(id, is_show)| {
            let row = rows.get(id)?;
            (level >= row.player_level).then(|| red_point(row, is_show))
        })
        .collect();
    if !points.is_empty() {
        let notify = UpdateRedPointNotify {
            red_point_list: points,
            ..UpdateRedPointNotify::default()
        };
        send_to(world, player, notify);
    }

    world.entity_mut(player).insert(LastCheck(now));
    rearm(world, player, now);
}

/// Official `checkRedPointOnPlayerLevelup`: each open point whose level the player just reached.
fn on_level_up(world: &mut World, player: Entity, old: u32, new: u32) {
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().h5.red_points;

    let reached = rows
        .iter()
        .filter(|row| is_open(row, now) && old < row.player_level && row.player_level <= new);
    let points: Vec<RedPointData> = reached.map(|row| red_point(row, true)).collect();
    if points.is_empty() {
        return;
    }
    let notify = UpdateRedPointNotify {
        red_point_list: points,
        ..UpdateRedPointNotify::default()
    };
    send_to(world, player, notify);
}

fn red_point(row: &RedPointConfigRow, is_show: bool) -> RedPointData {
    RedPointData {
        red_point_type: row.red_point_type,
        is_show,
        content_id: row.content_id,
        ..RedPointData::default()
    }
}

fn is_open(row: &RedPointConfigRow, at: UnixMillis) -> bool {
    row.trigger_time <= at && at < row.expire_time
}

/// Local day whose start is `second` past midnight, as official `getTimeDay`.
fn daily_day(at: UnixMillis, second: u32, zone: TimeZone) -> i64 {
    zone.local_day(at, i64::from(second) * 1000)
}

/// Official `getRedPointChangeBetweenTime`: each id turned on or off in `(last, now]`.
fn changes_between(
    rows: &Table<RedPointConfigRow>,
    last: UnixMillis,
    now: UnixMillis,
    zone: TimeZone,
) -> BTreeMap<u32, bool> {
    let mut changes = BTreeMap::new();
    let dailies = rows
        .iter()
        .filter(|row| row.is_daily_refresh && is_open(row, now));
    for row in dailies {
        let second = row.daily_refresh_second;
        if daily_day(last, second, zone) != daily_day(now, second, zone) {
            changes.insert(row.id, true);
        }
    }
    for row in rows.iter() {
        let edges = [(row.trigger_time, true), (row.expire_time, false)];
        for (at, is_show) in edges {
            if last < at && at <= now {
                changes.insert(row.id, is_show);
            }
        }
    }

    changes
}

/// Official `findNextUpdateRedPointTime`: the next edge, or the next daily refresh of an open id.
fn next_change(
    rows: &Table<RedPointConfigRow>,
    now: UnixMillis,
    zone: TimeZone,
) -> Option<UnixMillis> {
    let edges = rows
        .iter()
        .flat_map(|row| [row.trigger_time, row.expire_time]);
    let dailies = rows
        .iter()
        .filter(|row| row.is_daily_refresh && is_open(row, now))
        .map(|row| next_daily(now, row.daily_refresh_second, zone));

    edges.chain(dailies).filter(|&at| at > now).min()
}

/// The next local reading of `second` past midnight; a DST fold's second pass counts.
fn next_daily(now: UnixMillis, second: u32, zone: TimeZone) -> UnixMillis {
    let start_ms = i64::from(second) * 1000;
    let next = zone.day_start(daily_day(now, second, zone) + 1, start_ms);
    if next > now {
        return next;
    }

    // `day_start` took the fold's first pass, already gone; the same reading comes again.
    let ahead = zone.to_local(next) - zone.to_local(now);
    now.saturating_add(Duration::from_millis(u64::try_from(ahead).unwrap_or(0)))
}

fn rearm(world: &mut World, player: Entity, now: UnixMillis) {
    if let Some(&RedPointTimer(id)) = world.get::<RedPointTimer>(player) {
        cancel(world, id);
        world.entity_mut(player).remove::<RedPointTimer>();
    }
    let zone = world.resource::<DailyRules>().timezone;
    let data = world.resource::<GameData>().0.clone();
    let Some(next) = next_change(&data.activity().h5.red_points, now, zone) else {
        return;
    };
    let delay = Duration::from_millis(next.0 - now.0);
    if delay >= TIMER_HORIZON {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: player,
        callback: on_timer,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(RedPointTimer(id));
        }
        Err(error) => warn!("red point timer of {player} not started: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::H5ActivityTables;

    use super::*;
    use crate::testing::*;

    const HOUR_MS: u64 = 3_600_000;
    const POINT: u32 = 7;
    const RED_POINT_TYPE: u32 = 2;
    const CONTENT: u32 = 1002;

    fn row(trigger: u64, expire: u64, level: u32) -> RedPointConfigRow {
        RedPointConfigRow {
            id: POINT,
            red_point_type: RED_POINT_TYPE,
            content_id: CONTENT,
            player_level: level,
            trigger_time: UnixMillis(trigger),
            expire_time: UnixMillis(expire),
            ..RedPointConfigRow::default()
        }
    }

    fn harness(rows: Vec<RedPointConfigRow>) -> Harness {
        let h5 = H5ActivityTables {
            red_points: Table::from_rows("red points", rows).unwrap(),
            ..H5ActivityTables::default()
        };
        Harness::with_h5(h5)
    }

    fn shown(harness: &mut Harness) -> Vec<Vec<(u32, bool, u32)>> {
        let notifies: Vec<UpdateRedPointNotify> = harness.sent_of();
        notifies
            .into_iter()
            .map(|notify| {
                let points = notify.red_point_list.into_iter();
                points
                    .map(|point| (point.red_point_type, point.is_show, point.content_id))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn login_sends_no_red_point_even_for_an_open_one() {
        let mut harness = harness(vec![row(BEGIN.0, NOW.0 + DAY_MS, 1)]);

        assert!(shown(&mut harness).is_empty());
    }

    #[test]
    fn a_point_triggering_mid_session_shows_at_its_trigger_time() {
        let trigger = NOW.0 + HOUR_MS;
        let mut harness = harness(vec![row(trigger, trigger + DAY_MS, 1)]);
        harness.sent();

        harness.advance_to(UnixMillis(trigger));

        assert_eq!(shown(&mut harness), [[(RED_POINT_TYPE, true, CONTENT)]]);
    }

    #[test]
    fn a_point_expiring_mid_session_hides_at_its_expire_time() {
        let expire = NOW.0 + HOUR_MS;
        let mut harness = harness(vec![row(BEGIN.0, expire, 1)]);
        harness.sent();

        harness.advance_to(UnixMillis(expire));

        assert_eq!(shown(&mut harness), [[(RED_POINT_TYPE, false, CONTENT)]]);
    }

    #[test]
    fn a_point_above_the_player_level_is_not_sent() {
        let trigger = NOW.0 + HOUR_MS;
        let mut harness = harness(vec![row(trigger, trigger + DAY_MS, 40)]);
        harness.sent();

        harness.advance_to(UnixMillis(trigger));

        assert!(shown(&mut harness).is_empty());
    }

    #[test]
    fn a_change_a_day_or_more_away_arms_no_timer() {
        let far = harness(vec![row(NOW.0 + DAY_MS, NOW.0 + 2 * DAY_MS, 1)]);
        let near = harness(vec![row(NOW.0 + DAY_MS - 1, NOW.0 + 2 * DAY_MS, 1)]);

        assert!(far.world.get::<RedPointTimer>(far.player).is_none());
        assert!(near.world.get::<RedPointTimer>(near.player).is_some());
    }

    #[test]
    fn a_level_up_reaching_an_open_point_s_level_shows_it() {
        let mut harness = harness(vec![row(BEGIN.0, NOW.0 + DAY_MS, 40)]);
        harness.sent();

        harness.set_level(40);

        assert_eq!(shown(&mut harness), [[(RED_POINT_TYPE, true, CONTENT)]]);
    }

    #[test]
    fn a_level_up_short_of_the_point_s_level_shows_nothing() {
        let mut harness = harness(vec![row(BEGIN.0, NOW.0 + DAY_MS, 40)]);
        harness.sent();

        harness.set_level(39);

        assert!(shown(&mut harness).is_empty());
    }

    #[test]
    fn a_daily_point_shows_again_at_each_daily_refresh_second() {
        let daily = daily_row(3_600, BEGIN.0, NOW.0 + 3 * DAY_MS);
        // The harness zone is UTC and `NOW` is 12:00, so 01:00 the next day.
        let next = UnixMillis(NOW.0 + 13 * HOUR_MS);
        let mut harness = harness(vec![daily]);
        harness.sent();

        harness.advance_to(next);

        assert_eq!(shown(&mut harness), [[(RED_POINT_TYPE, true, CONTENT)]]);
    }

    fn daily_row(second: u32, trigger: u64, expire: u64) -> RedPointConfigRow {
        RedPointConfigRow {
            is_daily_refresh: true,
            daily_refresh_second: second,
            ..row(trigger, expire, 1)
        }
    }

    #[test]
    fn the_next_daily_refresh_counts_from_the_zone_s_midnight() {
        let rows = vec![daily_row(3_600, BEGIN.0, NOW.0 + 3 * DAY_MS)];
        let rows = Table::from_rows("red points", rows).unwrap();
        let zone: TimeZone = "Etc/GMT-8".parse().unwrap();

        // `NOW` is 20:00 at UTC+8, so 01:00 there is five hours on.
        let next = UnixMillis(NOW.0 + 5 * HOUR_MS);
        assert_eq!(next_change(&rows, NOW, zone), Some(next));
    }

    #[test]
    fn a_daily_refresh_in_a_dst_fold_s_repeated_hour_is_still_ahead() {
        let rows = vec![daily_row(5_400, 0, NOW.0)];
        let rows = Table::from_rows("red points", rows).unwrap();
        let zone: TimeZone = "America/New_York".parse().unwrap();
        // 2026-11-01 01:15 EST, after the first 01:30 EDT went by.
        let now = UnixMillis(1_793_513_700_000);

        let next = UnixMillis(now.0 + HOUR_MS / 4);
        assert_eq!(next_change(&rows, now, zone), Some(next));
    }

    #[test]
    fn a_point_on_and_off_inside_one_check_ends_off() {
        let rows = Table::from_rows("red points", vec![row(NOW.0 + 1, NOW.0 + 2, 1)]).unwrap();
        let zone = DailyRules::default().timezone;

        let changes = changes_between(&rows, NOW, UnixMillis(NOW.0 + 3), zone);

        assert_eq!(changes, BTreeMap::from([(POINT, false)]));
    }

    #[test]
    fn the_next_change_is_the_nearest_edge_after_now() {
        let later = RedPointConfigRow {
            id: POINT + 1,
            ..row(NOW.0 + 3, NOW.0 + 9, 1)
        };
        let rows = vec![row(BEGIN.0, NOW.0 + 5, 1), later];
        let rows = Table::from_rows("red points", rows).unwrap();
        let zone = DailyRules::default().timezone;

        assert_eq!(next_change(&rows, NOW, zone), Some(UnixMillis(NOW.0 + 3)));
        assert_eq!(next_change(&rows, UnixMillis(NOW.0 + 9), zone), None);
    }
}
