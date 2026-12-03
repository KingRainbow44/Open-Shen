//! `PingReq`: the answer, the ping timeout check, the ping checks.

use std::sync::atomic::AtomicU32;
use std::time::Duration;

use metrics::counter;
use open_shen_ecs::prelude::{Component, Entity, HandlerCtx, LastPing, Resource, WallClock, World};
use open_shen_player_core::basic::time::TickPivot;
use open_shen_proto::game::{PingReq, PingRsp};
use open_shen_types::{Retcode, UnixMillis};
use tracing::warn;

use crate::runtime::throttle;

/// The official `client_total_tick_time_config` default `max_delay_time`.
const TICK_MAX_DELAY_SECS: f64 = 30.0;
/// The official `unity_engine_timescale_limit` default.
pub const TIMESCALE_LIMIT: f32 = 2.0;

/// `[game.login_save] ping_checks` and `ping_timescale_limit`; absent is off.
#[derive(Resource, Clone, Copy, Debug)]
pub struct PingChecks {
    pub enabled: bool,
    pub timescale_limit: f32,
}

impl Default for PingChecks {
    fn default() -> Self {
        Self {
            enabled: false,
            timescale_limit: TIMESCALE_LIMIT,
        }
    }
}

/// Runtime only: the official `last_ping_sent_ms_` and `last_unity_engine_time_`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PingClock {
    sent_ms: UnixMillis,
    ue_time: f32,
}

pub(crate) fn on_ping(world: &mut World, ctx: &HandlerCtx, req: PingReq) -> PingRsp {
    let now = world.resource::<WallClock>().now();
    let checks = world
        .get_resource::<PingChecks>()
        .copied()
        .unwrap_or_default();
    let tick_time_ok = track_tick_time(world, ctx.player, req.total_tick_time, now);
    if checks.enabled {
        if !tick_time_ok {
            report_tick_time_failure(ctx, req.total_tick_time);
        }
        // A head without `sent_ms` is checked as sent at 0, as official does.
        let sent_ms = ctx.sent_ms.unwrap_or(UnixMillis(0));
        check_timescale(world, ctx, sent_ms, req.ue_time, checks.timescale_limit);
    }
    PingRsp {
        retcode: Retcode::SUCC.0,
        seq: req.seq,
        client_time: req.client_time,
        ..PingRsp::default()
    }
}

/// Runs on every ping, as official `onPingReq` does; only a moved pivot is written back.
fn track_tick_time(
    world: &mut World,
    player: Entity,
    total_tick_time: f64,
    now: UnixMillis,
) -> bool {
    let mut entity = world.entity_mut(player);
    let before = entity.get::<TickPivot>().copied().unwrap_or_default();
    let mut pivot = before;
    let ok = tick_time_ok(&mut pivot, total_tick_time, now);
    if pivot != before {
        entity.insert(pivot);
    }

    ok
}

/// Logs and counts only, as the official anti-cheat log does; the session stays open.
fn report_tick_time_failure(ctx: &HandlerCtx, total_tick_time: f64) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    counter!("open_shen_game_ping_check_failures_total", "check" => "tick_time").increment(1);
    if let Some(count) = throttle(&FAILURES) {
        warn!(
            "player {} total_tick_time {total_tick_time} outran the server clock ({count} so far)",
            ctx.uid.0
        );
    }
}

/// The official `checkAndUpdateClientTotalTickTime`: false when the client clock outran ours.
fn tick_time_ok(pivot: &mut TickPivot, total_tick_time: f64, now: UnixMillis) -> bool {
    if total_tick_time == 0.0 {
        return true;
    }
    let unix_secs = now.0 as f64 / 1000.0;
    let delayed_secs = unix_secs - TICK_MAX_DELAY_SECS;
    // `time shift` then `time reset` or a restart can leave our clock behind the saved pivot.
    if unix_secs < pivot.unix_secs {
        pivot.unix_secs = delayed_secs;
        pivot.client_secs = total_tick_time;
    }
    let ok = pivot.client_secs <= total_tick_time
        && total_tick_time - pivot.client_secs <= unix_secs - pivot.unix_secs;
    if delayed_secs - total_tick_time >= pivot.unix_secs - pivot.client_secs {
        pivot.unix_secs = delayed_secs;
        pivot.client_secs = total_tick_time;
    }
    pivot.total_tick_secs = pivot.total_tick_secs.max(total_tick_time);
    ok
}

/// Logs and counts only, as the official anti-cheat log does; the session stays open.
fn check_timescale(
    world: &mut World,
    ctx: &HandlerCtx,
    sent_ms: UnixMillis,
    ue_time: f32,
    limit: f32,
) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);

    let mut entity = world.entity_mut(ctx.player);
    let mut last = entity.get::<PingClock>().copied().unwrap_or_default();
    let ok = timescale_ok(&mut last, sent_ms, ue_time, limit);
    entity.insert(last);
    if ok {
        return;
    }

    counter!("open_shen_game_ping_check_failures_total", "check" => "ue_time").increment(1);
    if let Some(count) = throttle(&FAILURES) {
        warn!(
            "player {} failed the timescale check, ue_time {ue_time} ({count} so far)",
            ctx.uid.0
        );
    }
}

/// The official `anticheatCheckOnPingReq`: false when the client clock runs too fast or backwards.
fn timescale_ok(last: &mut PingClock, sent_ms: UnixMillis, ue_time: f32, limit: f32) -> bool {
    // Signed, as the official `int64_t`: a head older than the last one must come out negative.
    let delta_ms = sent_ms.0.wrapping_sub(last.sent_ms.0) as i64;
    let delta_secs = 0.001 * delta_ms as f32;
    let timescale = if delta_secs == 0.0 {
        0.0
    } else {
        (ue_time - last.ue_time) / delta_secs
    };

    *last = PingClock { sent_ms, ue_time };

    !(delta_secs < 0.0 || timescale < 0.0 || timescale >= limit || ue_time.is_nan())
}

/// The official `Player::onTimer` check: silent for longer than `timeout` since the last ping.
pub(crate) fn ping_timed_out(last: Option<LastPing>, now: UnixMillis, timeout: Duration) -> bool {
    last.is_some_and(|LastPing(at)| now.saturating_since(at) > timeout)
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ClientSeq, Uid};

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(120);
    /// 2026-11-19 00:00:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_795_046_400_000);
    const NOW_SECS: f64 = 1_795_046_400.0;

    fn ping_world(checks: PingChecks) -> (World, HandlerCtx) {
        let mut world = World::new();
        world.insert_resource(WallClock::new(NOW));
        world.insert_resource(checks);
        let player = world.spawn_empty().id();
        let ctx = HandlerCtx {
            uid: Uid(10001),
            player,
            client_seq: ClientSeq(9),
            sent_ms: None,
        };
        (world, ctx)
    }

    fn ue_ping(ue_time: f32) -> PingReq {
        PingReq {
            seq: 4,
            ue_time,
            ..PingReq::default()
        }
    }

    fn clock(sent_ms: u64, ue_time: f32) -> PingClock {
        PingClock {
            sent_ms: UnixMillis(sent_ms),
            ue_time,
        }
    }

    fn tick_ping(total_tick_time: f64) -> PingReq {
        PingReq {
            seq: 4,
            total_tick_time,
            ..PingReq::default()
        }
    }

    #[test]
    fn ping_rsp_echoes_seq_and_client_time() {
        let mut world = World::new();
        world.insert_resource(WallClock::new(UnixMillis(5_000)));
        let player = world.spawn_empty().id();
        let ctx = HandlerCtx {
            uid: Uid(10001),
            player,
            client_seq: ClientSeq(9),
            sent_ms: None,
        };
        let req = PingReq {
            seq: 4,
            client_time: 77,
            ..PingReq::default()
        };
        let rsp = on_ping(&mut world, &ctx, req);
        assert_eq!(
            (rsp.retcode, rsp.seq, rsp.client_time),
            (Retcode::SUCC.0, 4, 77)
        );
    }

    #[test]
    fn a_player_silent_past_the_ping_timeout_is_timed_out() {
        let last = Some(LastPing(UnixMillis(1_000)));
        assert!(!ping_timed_out(last, UnixMillis(121_000), TIMEOUT));
        assert!(ping_timed_out(last, UnixMillis(121_001), TIMEOUT));
    }

    #[test]
    fn a_player_that_never_pinged_is_not_timed_out() {
        assert!(!ping_timed_out(None, UnixMillis(u64::MAX), TIMEOUT));
    }

    #[test]
    fn ping_checks_off_still_track_the_highest_tick_time() {
        let (mut world, ctx) = ping_world(PingChecks::default());
        on_ping(&mut world, &ctx, tick_ping(100.0));
        on_ping(&mut world, &ctx, tick_ping(99.0));
        let pivot = world.get::<TickPivot>(ctx.player).unwrap();
        assert_eq!(pivot.total_tick_secs, 100.0);
    }

    #[test]
    fn a_zero_tick_time_leaves_no_pivot_to_save() {
        let (mut world, ctx) = ping_world(PingChecks::default());
        on_ping(&mut world, &ctx, tick_ping(0.0));
        assert_eq!(world.get::<TickPivot>(ctx.player), None);
    }

    #[test]
    fn the_first_tick_time_sets_the_pivot_thirty_seconds_back() {
        let mut pivot = TickPivot::default();
        assert!(tick_time_ok(&mut pivot, 100.0, NOW));
        let expected = TickPivot {
            client_secs: 100.0,
            unix_secs: NOW_SECS - TICK_MAX_DELAY_SECS,
            total_tick_secs: 100.0,
        };
        assert_eq!(pivot, expected);
    }

    #[test]
    fn the_highest_tick_time_seen_is_kept() {
        let mut pivot = TickPivot::default();
        tick_time_ok(&mut pivot, 100.0, NOW);
        tick_time_ok(&mut pivot, 99.0, NOW);
        assert_eq!(pivot.total_tick_secs, 100.0);
    }

    #[test]
    fn a_client_counting_on_from_the_saved_total_passes_against_the_saved_pivot() {
        let mut pivot = TickPivot {
            client_secs: 3_600.0,
            unix_secs: NOW_SECS - 600.0,
            total_tick_secs: 3_630.0,
        };
        let next_day = UnixMillis(NOW.0 + 86_400_000);
        assert!(tick_time_ok(&mut pivot, 3_635.0, next_day));
    }

    #[test]
    fn a_client_clock_running_with_ours_passes_and_moves_the_pivot() {
        let mut pivot = TickPivot::default();
        tick_time_ok(&mut pivot, 100.0, NOW);
        let later = UnixMillis(NOW.0 + 10_000);
        assert!(tick_time_ok(&mut pivot, 110.0, later));
        assert_eq!(pivot.client_secs, 110.0);
    }

    #[test]
    fn a_tick_time_ahead_of_the_wall_clock_past_the_delay_is_a_tick_time_failure() {
        let mut pivot = TickPivot::default();
        tick_time_ok(&mut pivot, 100.0, NOW);
        let later = UnixMillis(NOW.0 + 10_000);
        assert!(tick_time_ok(&mut pivot, 140.0, later));
        assert!(!tick_time_ok(&mut pivot, 140.1, later));
    }

    #[test]
    fn a_tick_time_behind_the_pivot_is_a_tick_time_failure() {
        let mut pivot = TickPivot::default();
        tick_time_ok(&mut pivot, 100.0, NOW);
        assert!(!tick_time_ok(&mut pivot, 99.0, NOW));
    }

    #[test]
    fn a_clock_moved_back_behind_the_pivot_takes_a_new_pivot() {
        let mut pivot = TickPivot {
            client_secs: 3_600.0,
            unix_secs: NOW_SECS + 86_400.0,
            total_tick_secs: 3_600.0,
        };
        assert!(tick_time_ok(&mut pivot, 3_610.0, NOW));
        assert_eq!(pivot.unix_secs, NOW_SECS - TICK_MAX_DELAY_SECS);
        assert_eq!(pivot.client_secs, 3_610.0);
    }

    #[test]
    fn a_zero_tick_time_is_not_checked() {
        let mut pivot = TickPivot::default();
        tick_time_ok(&mut pivot, 100.0, NOW);
        let before = pivot;
        assert!(tick_time_ok(&mut pivot, 0.0, NOW));
        assert_eq!(pivot, before);
    }

    #[test]
    fn a_ping_check_failure_still_answers_the_ping() {
        let checks = PingChecks {
            enabled: true,
            ..PingChecks::default()
        };
        let (mut world, ctx) = ping_world(checks);
        on_ping(&mut world, &ctx, tick_ping(100.0));
        let rsp = on_ping(&mut world, &ctx, tick_ping(50.0));
        assert_eq!((rsp.retcode, rsp.seq), (Retcode::SUCC.0, 4));
        assert_eq!(
            world.get::<TickPivot>(ctx.player).unwrap().client_secs,
            50.0
        );
    }

    fn stamped(ctx: HandlerCtx, sent_ms: u64) -> HandlerCtx {
        HandlerCtx {
            sent_ms: Some(UnixMillis(sent_ms)),
            ..ctx
        }
    }

    #[test]
    fn ping_checks_off_never_runs_the_timescale_check() {
        let (mut world, ctx) = ping_world(PingChecks::default());
        on_ping(&mut world, &stamped(ctx, 10_000), ue_ping(f32::NAN));
        assert_eq!(world.get::<PingClock>(ctx.player), None);
    }

    #[test]
    fn a_ping_without_a_sent_ms_is_timescale_checked_as_sent_at_zero() {
        let checks = PingChecks {
            enabled: true,
            ..PingChecks::default()
        };
        let (mut world, ctx) = ping_world(checks);
        on_ping(&mut world, &ctx, ue_ping(5.0));
        assert_eq!(world.get::<PingClock>(ctx.player), Some(&clock(0, 5.0)));
    }

    #[test]
    fn the_first_ping_passes_against_the_zero_start() {
        let mut last = PingClock::default();
        assert!(timescale_ok(&mut last, NOW, 3_600.0, TIMESCALE_LIMIT));
        assert_eq!(last, clock(NOW.0, 3_600.0));
    }

    #[test]
    fn a_client_at_normal_speed_passes_and_keeps_the_new_values() {
        let mut last = clock(10_000, 5.0);
        assert!(timescale_ok(
            &mut last,
            UnixMillis(12_000),
            7.0,
            TIMESCALE_LIMIT
        ));
        assert_eq!(last, clock(12_000, 7.0));
    }

    #[test]
    fn a_timescale_at_the_limit_is_a_ue_time_failure() {
        let mut last = clock(10_000, 5.0);
        assert!(timescale_ok(
            &mut last,
            UnixMillis(12_000),
            8.99,
            TIMESCALE_LIMIT
        ));

        let mut last = clock(10_000, 5.0);
        assert!(!timescale_ok(
            &mut last,
            UnixMillis(12_000),
            9.0,
            TIMESCALE_LIMIT
        ));
        assert_eq!(last, clock(12_000, 9.0));
    }

    #[test]
    fn a_sent_ms_going_back_is_a_ue_time_failure() {
        let mut last = clock(12_000, 5.0);
        assert!(!timescale_ok(
            &mut last,
            UnixMillis(10_000),
            5.0,
            TIMESCALE_LIMIT
        ));
    }

    #[test]
    fn a_ue_time_going_back_is_a_ue_time_failure() {
        let mut last = clock(10_000, 5.0);
        assert!(!timescale_ok(
            &mut last,
            UnixMillis(12_000),
            4.0,
            TIMESCALE_LIMIT
        ));
    }

    #[test]
    fn a_repeated_sent_ms_counts_as_timescale_zero() {
        let mut last = clock(10_000, 5.0);
        assert!(timescale_ok(
            &mut last,
            UnixMillis(10_000),
            50.0,
            TIMESCALE_LIMIT
        ));
    }

    #[test]
    fn a_nan_ue_time_is_a_ue_time_failure() {
        let mut last = clock(10_000, 5.0);
        assert!(!timescale_ok(
            &mut last,
            UnixMillis(12_000),
            f32::NAN,
            TIMESCALE_LIMIT
        ));
    }

    #[test]
    fn a_timescale_failure_still_answers_the_ping() {
        let checks = PingChecks {
            enabled: true,
            ..PingChecks::default()
        };
        let (mut world, ctx) = ping_world(checks);
        on_ping(&mut world, &stamped(ctx, 10_000), ue_ping(5.0));

        let rsp = on_ping(&mut world, &stamped(ctx, 12_000), ue_ping(50.0));
        assert_eq!((rsp.retcode, rsp.seq), (Retcode::SUCC.0, 4));
        assert_eq!(
            world.get::<PingClock>(ctx.player),
            Some(&clock(12_000, 50.0))
        );
    }
}
