//! Leaving a co-op world: back to one's own world, the host's kick, and the dissolve.

use open_shen_ecs::prelude::{
    HandlerCtx, PlayerIndex, Recipient, Registrar, World, WorldKind, emit, send,
};
use open_shen_proto::game::player_quit_from_mp_notify::QuitReason;
use open_shen_proto::game::{
    BackMyWorldReq, BackMyWorldRsp, PlayerQuitFromMpNotify, SceneKickPlayerNotify,
    SceneKickPlayerReq, SceneKickPlayerRsp,
};
use open_shen_types::{Retcode, Uid};
use open_shen_world_scene::world::{WorldMode, WorldState, notify_mp_mode, set_mode};

use super::judge::{Back, can_back, can_kick};
use super::{PlayerLeftWorld, Target, send_now};
use crate::runtime::{WorldCx, WorldKey, defer};
use crate::save::{LeaveReason, leave_world};

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_back_my_world);
    r.on_request(on_scene_kick_player);
}

/// The response goes first; the quit notify and the leave follow it, deferred past the flush.
fn on_back_my_world(world: &mut World, ctx: &HandlerCtx, _: BackMyWorldReq) -> BackMyWorldRsp {
    let retcode = match can_back(world, ctx.player) {
        Ok(Back::Home) => {
            let uid = ctx.uid;
            defer(world, move |cx| {
                go_home(cx, uid, QuitReason::BACK_TO_MY_WORLD)
            });
            Retcode::SUCC
        }
        Ok(Back::Stay) => Retcode::SUCC,
        Err(retcode) => retcode,
    };
    BackMyWorldRsp {
        retcode: retcode.0,
        ..BackMyWorldRsp::default()
    }
}

fn on_scene_kick_player(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SceneKickPlayerReq,
) -> SceneKickPlayerRsp {
    let target = Uid(req.target_uid);
    let rsp = |retcode: Retcode| SceneKickPlayerRsp {
        retcode: retcode.0,
        target_uid: req.target_uid,
        ..SceneKickPlayerRsp::default()
    };
    if let Err(retcode) = can_kick(world, ctx.uid, target) {
        return rsp(retcode);
    }

    let kicked = SceneKickPlayerNotify {
        kicker_uid: ctx.uid.0,
        target_uid: target.0,
        ..SceneKickPlayerNotify::default()
    };
    send(world, Recipient::World { except: None }, kicked);
    send(
        world,
        Recipient::Player(target),
        quit(QuitReason::KICK_BY_HOST),
    );
    let home = LeaveReason::Transfer(Target::Player(target));
    defer(world, move |cx| leave_world(cx, target, home));
    rsp(Retcode::SUCC)
}

/// Called by `leave_world` before the host is extracted; sends each guest home first.
pub(crate) fn dissolve(cx: &mut WorldCx<'_>, reason: LeaveReason) {
    let host = cx.key().owner;
    let quit = match reason {
        LeaveReason::Transfer(Target::Home(_)) => QuitReason::KICK_BY_HOST_ENTER_HOME,
        _ => QuitReason::KICK_BY_HOST_LOGOUT,
    };
    let guests: Vec<Uid> = cx
        .world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .filter(|uid| *uid != host)
        .collect();
    for guest in guests {
        go_home(cx, guest, quit);
    }
}

/// The quit notify straight onto the session, then the transfer to the player's own world.
fn go_home(cx: &mut WorldCx<'_>, uid: Uid, reason: QuitReason) {
    if cx.world.resource::<PlayerIndex>().get(uid).is_none() {
        return;
    }
    send_now(cx, uid, quit(reason).into());
    leave_world(cx, uid, LeaveReason::Transfer(Target::Player(uid)));
}

fn quit(reason: QuitReason) -> PlayerQuitFromMpNotify {
    PlayerQuitFromMpNotify {
        reason,
        ..PlayerQuitFromMpNotify::default()
    }
}

/// After `uid` left the world `key`: a guest leaving is `PlayerLeftWorld`, the last one ends mp.
pub(crate) fn left(world: &mut World, key: WorldKey, uid: Uid) {
    if key.kind != WorldKind::Big || key.owner == uid {
        return;
    }
    emit(
        world,
        PlayerLeftWorld {
            host: key.owner,
            uid,
        },
    );
    let guests = world
        .resource::<PlayerIndex>()
        .iter()
        .filter(|(present, _)| *present != key.owner)
        .count();
    let multi = world
        .get_resource::<WorldState>()
        .is_some_and(|state| state.mode == WorldMode::Multi);
    if guests == 0 && multi {
        set_mode(world, WorldMode::Single);
        notify_mp_mode(world, Recipient::World { except: None });
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::WorldKind;
    use open_shen_proto::game::player_quit_from_mp_notify::QuitReason;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_transport::proto::transfer_target;
    use open_shen_transport::tunnel::{CloseReason, OutboundBatch};
    use open_shen_world_scene::enter::TransferReason;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::{WorldMode, WorldState, set_mode};

    use open_shen_ecs::prelude::WallClock;
    use open_shen_proto::game::PlayerLogoutReq;
    use open_shen_proto::game::player_apply_enter_mp_result_notify::Reason;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::coop::PlayerLeftWorld;
    use crate::coop::admit::{AllowedGuests, big};
    use crate::coop::judge::{Judgement, agree_slots, host_judges};
    use crate::coop::testing::{self, Coop, GUEST, HOST};
    use crate::runtime::testing::Sent;

    const KEY: WorldKey = WorldKey {
        kind: WorldKind::Big,
        owner: HOST,
    };

    #[test]
    fn the_last_guest_leaving_switches_the_world_to_single() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let guests = [GUEST, Uid(30002)]
            .map(|uid| testing::player(&mut world, &registry, uid, SceneKind::BigWorld));
        set_mode(&mut world, WorldMode::Multi);
        for (uid, guest) in [GUEST, Uid(30002)].into_iter().zip(guests) {
            assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
            registry.extract_player(&mut world, uid).unwrap();
            if world.get_entity(guest).is_ok() {
                world.despawn(guest);
            }
            left(&mut world, KEY, uid);
        }
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Single);
        let left_world = testing::emitted::<PlayerLeftWorld>(&mut world, &registry);
        let expected = [GUEST, Uid(30002)].map(|uid| PlayerLeftWorld { host: HOST, uid });
        assert_eq!(left_world, expected);
    }

    #[test]
    fn the_last_guest_leaving_tells_the_host_the_world_is_single() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        for uid in [GUEST, Uid(30002)] {
            testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        }
        set_mode(&mut world, WorldMode::Multi);

        let mut flags = Vec::new();
        for uid in [GUEST, Uid(30002)] {
            registry.extract_player(&mut world, uid).unwrap();
            testing::sent(&mut world);
            left(&mut world, KEY, uid);
            flags.push(testing::mp_flags(&testing::sent(&mut world)));
        }

        let everyone = Recipient::World { except: None };
        assert_eq!(flags, [vec![], vec![(everyone, Some(0))]]);
    }

    #[test]
    fn the_host_leaving_raises_nothing() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        registry.extract_player(&mut world, HOST).unwrap();
        left(&mut world, KEY, HOST);
        assert!(testing::emitted::<PlayerLeftWorld>(&mut world, &registry).is_empty());
    }

    fn home() -> Option<transfer_target::Target> {
        Some(transfer_target::Target::PlayerUid(GUEST.0))
    }

    fn quit_reason(packets: &[Packet]) -> Option<QuitReason> {
        packets.iter().find_map(|packet| match packet {
            Packet::PlayerQuitFromMpNotify(notify) => Some(notify.reason),
            _ => None,
        })
    }

    async fn mode(coop: &Coop) -> WorldMode {
        coop.on(HOST, |world| world.resource::<WorldState>().mode)
            .await
    }

    #[tokio::test(start_paused = true)]
    async fn back_my_world_responds_before_the_quit_notify() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(9, BackMyWorldReq::default().into(), 10);
        let last = MessageKind::PlayerQuitFromMpNotify;
        let packets = coop.harness.gate.packets_until(9, last).await;
        let kinds: Vec<_> = packets.iter().map(Packet::kind).collect();
        let rsp = kinds
            .iter()
            .position(|kind| *kind == MessageKind::BackMyWorldRsp);
        assert_eq!(rsp, Some(kinds.len() - 2));
        assert_eq!(quit_reason(&packets), Some(QuitReason::BACK_TO_MY_WORLD));
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_guest_returns_to_its_own_world_as_team_back() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(9, BackMyWorldReq::default().into(), 10);
        let (target, blob, version) = coop.transferred(9, GUEST).await;
        let packets = coop.arrive(10, GUEST, target, (blob, version)).await;
        let reason = packets.iter().find_map(|packet| match packet {
            Packet::PlayerEnterSceneNotify(notify) => Some(notify.enter_reason),
            _ => None,
        });
        assert_eq!(reason, Some(TransferReason::TeamBack.code()));
        assert_eq!(coop.harness.world(GUEST.0).key(), big(GUEST));
        assert_eq!(mode(&coop).await, WorldMode::Single);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_host_kicks_a_guest_back_to_its_own_world() {
        let mut coop = Coop::joined().await;
        let kick = SceneKickPlayerReq {
            target_uid: GUEST.0,
            ..SceneKickPlayerReq::default()
        };
        coop.harness.gate.send_packet(7, kick.into(), 10);
        let (mut retcode, mut quit) = (None, None);
        while retcode.is_none() || quit.is_none() {
            match coop.harness.gate.next_sent().await {
                Sent::Packet(7, Packet::SceneKickPlayerRsp(rsp), _) => retcode = Some(rsp.retcode),
                Sent::Packet(9, Packet::PlayerQuitFromMpNotify(notify), _) => {
                    quit = Some(notify.reason);
                }
                _ => {}
            }
        }
        assert_eq!(retcode, Some(Retcode::SUCC.0));
        assert_eq!(quit, Some(QuitReason::KICK_BY_HOST));
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn dissolve_sends_every_guest_home_before_the_host_leaves() {
        let mut coop = Coop::joined().await;
        let logout = PlayerLogoutReq::default().into();
        coop.harness.gate.send_packet(7, logout, 10);
        let mut quit = None;
        loop {
            match coop.harness.gate.next_sent().await {
                Sent::Packet(9, Packet::PlayerQuitFromMpNotify(notify), _) => {
                    quit = Some(notify.reason);
                }
                Sent::Closed(7, reason) => {
                    assert_eq!(reason, CloseReason::ClientClose);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(quit, Some(QuitReason::KICK_BY_HOST_LOGOUT));
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_disconnected_guest_keeps_its_slot_for_the_120_s_hold() {
        let coop = Coop::joined().await;
        let mut batch = OutboundBatch::default();
        batch.session_close(coop.harness.gate.key(9).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(batch).unwrap();
        coop.pass(110).await;
        let held = coop.on(HOST, |world| {
            let now = world.resource::<WallClock>().now();
            let until = UnixMillis(now.0 + 60_000);
            let mut allowed = world.get_resource_or_init::<AllowedGuests>();
            allowed.allow(Uid(40001), until);
            allowed.allow(Uid(40002), until);
            let present = world.resource::<PlayerIndex>().get(GUEST).is_some();
            (
                present,
                host_judges(world, HOST, now),
                agree_slots(world, now),
            )
        });
        let full = (
            true,
            Judgement::Refuse(Reason::MAX_PLAYER),
            Err(Retcode::MP_ALLOW_ENTER_PLAYER_FULL),
        );
        assert_eq!(held.await, full);
        coop.pass(11).await;
        let gone = coop.on(HOST, |world| {
            let present = world.resource::<PlayerIndex>().get(GUEST).is_some();
            (present, world.resource::<WorldState>().mode)
        });
        assert_eq!(gone.await, (false, WorldMode::Single));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_guest_logging_in_again_lands_back_in_the_hosts_scene() {
        let mut coop = Coop::joined().await;
        let mut batch = OutboundBatch::default();
        batch.session_close(coop.harness.gate.key(9).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(batch).unwrap();
        coop.pass(10).await;
        let packets = coop.relogin(10, GUEST).await;
        let entered = testing::entered(&packets);
        assert_eq!(
            entered,
            Some((Retcode::SUCC.0, 3, TransferReason::Login.code()))
        );
        coop.placed(10, &packets).await;
        assert_eq!(coop.harness.world(GUEST.0).key(), big(HOST));
        assert_eq!(mode(&coop).await, WorldMode::Multi);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopping_coop_world_sends_every_guest_home() {
        let mut coop = Coop::joined().await;
        coop.world(HOST).shutdown().await;
        let last = MessageKind::PlayerQuitFromMpNotify;
        let packets = coop.harness.gate.packets_until(9, last).await;
        assert_eq!(quit_reason(&packets), Some(QuitReason::KICK_BY_HOST_LOGOUT));
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_disconnect_keeps_the_guests_for_the_120_s_hold() {
        let mut coop = Coop::joined().await;
        let mut batch = OutboundBatch::default();
        batch.session_close(coop.harness.gate.key(7).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(batch).unwrap();
        coop.pass(110).await;
        assert!(coop.none(9, MessageKind::PlayerQuitFromMpNotify).await);
        assert_eq!(coop.harness.world(GUEST.0).key(), big(HOST));
        coop.pass(10).await;
        let last = MessageKind::PlayerQuitFromMpNotify;
        let packets = coop.harness.gate.packets_until(9, last).await;
        assert_eq!(quit_reason(&packets), Some(QuitReason::KICK_BY_HOST_LOGOUT));
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }
}
