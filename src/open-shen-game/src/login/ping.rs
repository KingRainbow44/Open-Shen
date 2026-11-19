//! `PingReq`: the answer, the last ping time the ping timeout reads, the ping checks.

use std::sync::atomic::AtomicU32;
use std::time::Duration;

use metrics::counter;
use open_shen_ecs::prelude::{Component, HandlerCtx, Resource, WallClock, World};
use open_shen_proto::game::{PingReq, PingRsp};
use open_shen_types::{Retcode, UnixMillis};
use tracing::warn;

use crate::runtime::throttle;

/// The official `client_total_tick_time_config` default `max_delay_time`.
const TICK_MAX_DELAY_SECS: f64 = 30.0;

/// Runtime only; a player that never pinged has none and is never timed out.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastPing(pub UnixMillis);

/// `[game.login_save] ping_checks`; absent is off.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct PingChecks {
    pub enabled: bool,
}

/// Runtime only: the official `pivot_client_time_` and `pivot_unix_time_`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct TickPivot {
    client_secs: f64,
    unix_secs: f64,
}

pub(crate) fn on_ping(world: &mut World, ctx: &HandlerCtx, req: PingReq) -> PingRsp {
    let now = world.resource::<WallClock>().now();
    world.entity_mut(ctx.player).insert(LastPing(now));
    let checks = world
        .get_resource::<PingChecks>()
        .copied()
        .unwrap_or_default();
    if checks.enabled {
        check_tick_time(world, ctx, req.total_tick_time, now);
    }
    PingRsp {
        retcode: Retcode::SUCC.0,
        seq: req.seq,
        client_time: req.client_time,
        ..PingRsp::default()
    }
}

/// Logs and counts only, as the official anti-cheat log does; the session stays open.
fn check_tick_time(world: &mut World, ctx: &HandlerCtx, total_tick_time: f64, now: UnixMillis) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let mut entity = world.entity_mut(ctx.player);
    let mut pivot = entity.get::<TickPivot>().copied().unwrap_or_default();
    let ok = tick_time_ok(&mut pivot, total_tick_time, now);
    entity.insert(pivot);
    if ok {
        return;
    }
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
    let ok = pivot.client_secs <= total_tick_time
        && total_tick_time - pivot.client_secs <= unix_secs - pivot.unix_secs;
    let delayed_secs = unix_secs - TICK_MAX_DELAY_SECS;
    if delayed_secs - total_tick_time >= pivot.unix_secs - pivot.client_secs {
        pivot.unix_secs = delayed_secs;
        pivot.client_secs = total_tick_time;
    }
    ok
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
        assert_eq!(
            world.get::<LastPing>(player),
            Some(&LastPing(UnixMillis(5_000)))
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
    fn ping_checks_off_never_runs_the_tick_time_check() {
        let (mut world, ctx) = ping_world(PingChecks { enabled: false });
        on_ping(&mut world, &ctx, tick_ping(NOW_SECS + 1.0));
        assert_eq!(world.get::<TickPivot>(ctx.player), None);
    }

    #[test]
    fn the_first_tick_time_sets_the_pivot_thirty_seconds_back() {
        let mut pivot = TickPivot::default();
        assert!(tick_time_ok(&mut pivot, 100.0, NOW));
        let expected = TickPivot {
            client_secs: 100.0,
            unix_secs: NOW_SECS - TICK_MAX_DELAY_SECS,
        };
        assert_eq!(pivot, expected);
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
    fn a_zero_tick_time_is_not_checked() {
        let mut pivot = TickPivot::default();
        tick_time_ok(&mut pivot, 100.0, NOW);
        let before = pivot;
        assert!(tick_time_ok(&mut pivot, 0.0, NOW));
        assert_eq!(pivot, before);
    }

    #[test]
    fn a_ping_check_failure_still_answers_the_ping() {
        let (mut world, ctx) = ping_world(PingChecks { enabled: true });
        on_ping(&mut world, &ctx, tick_ping(100.0));
        let rsp = on_ping(&mut world, &ctx, tick_ping(50.0));
        assert_eq!((rsp.retcode, rsp.seq), (Retcode::SUCC.0, 4));
        assert_eq!(
            world.get::<TickPivot>(ctx.player).unwrap().client_secs,
            50.0
        );
    }
}
