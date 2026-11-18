//! `PingReq`: the answer, and the last ping time the ping timeout reads.

use std::time::Duration;

use open_shen_ecs::prelude::{Component, HandlerCtx, WallClock, World};
use open_shen_proto::game::{PingReq, PingRsp};
use open_shen_types::{Retcode, UnixMillis};

/// Runtime only; a player that never pinged has none and is never timed out.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastPing(pub UnixMillis);

pub(crate) fn on_ping(world: &mut World, ctx: &HandlerCtx, req: PingReq) -> PingRsp {
    let now = world.resource::<WallClock>().now();
    world.entity_mut(ctx.player).insert(LastPing(now));
    PingRsp {
        retcode: Retcode::SUCC.0,
        seq: req.seq,
        client_time: req.client_time,
        ..PingRsp::default()
    }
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

    #[test]
    fn ping_rsp_echoes_seq_and_client_time() {
        let mut world = World::new();
        world.insert_resource(WallClock::new(UnixMillis(5_000)));
        let player = world.spawn_empty().id();
        let ctx = HandlerCtx {
            uid: Uid(10001),
            player,
            client_seq: ClientSeq(9),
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
}
