//! Leaving a co-op world: back to one's own world, the host's kick, and the dissolve.

use open_shen_ecs::prelude::{
    Entity, HandlerCtx, Outbox, PlayerIndex, Recipient, Registrar, Resource, WallClock, World,
    WorldKind, WorldOwner, emit, send,
};
use open_shen_feature_match::match_state::{MatchState, on_team_started};
use open_shen_player_core::scene_progress::is_point_unlocked;
use open_shen_player_core::team::{selected_avatars, share_grown_field};
use open_shen_proto::game::player_quit_from_mp_notify::QuitReason;
use open_shen_proto::game::{
    BackMyWorldReq, BackMyWorldRsp, ChangeWorldToSingleModeReq, ChangeWorldToSingleModeRsp,
    ClientReconnectNotify, ClientReconnectReason, MpBlockNotify, PlayerQuitFromMpNotify,
    QuitMpAndTransToPointReq, SceneKickPlayerNotify, SceneKickPlayerReq, SceneKickPlayerRsp,
};
use open_shen_types::{PointId, Retcode, SceneId, Uid};
use open_shen_world_gadget::rescale_monsters;
use open_shen_world_scene::enter::{
    ArrivalFrom, Resolved, TransferDest, TransferReason, resolve, set_return_location,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::grow_field;
use open_shen_world_scene::world::{WorldMode, WorldState, notify_mp_mode, set_mode};
use tracing::debug;

use super::admit::left_unentered;
use super::chat::{Hint, hint};
use super::judge::{Back, MpBlock, QuitMp, can_back, can_kick, quit_mp, quit_mp_valid_time};
use super::{PlayerLeftWorld, Return, Target, send_now};
use crate::runtime::{WorldCx, WorldKey, defer};
use crate::save::{LeaveReason, leave_world};
use crate::seam::refresh_facts;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_back_my_world);
    r.on_request(on_change_world_to_single_mode);
    r.on_notify::<QuitMpAndTransToPointReq>(on_quit_mp_and_trans_to_point);
    r.on_request(on_scene_kick_player);
}

fn on_back_my_world(world: &mut World, ctx: &HandlerCtx, _: BackMyWorldReq) -> BackMyWorldRsp {
    BackMyWorldRsp {
        retcode: back(world, ctx).0,
        ..BackMyWorldRsp::default()
    }
}

/// The 7.2 co-op menu's leave, sent by the guest and the host alike.
fn on_change_world_to_single_mode(
    world: &mut World,
    ctx: &HandlerCtx,
    _: ChangeWorldToSingleModeReq,
) -> ChangeWorldToSingleModeRsp {
    let retcode = back(world, ctx);
    // The time is filled only on a refusal.
    let quit_mp_valid_time = if retcode.is_success() {
        0
    } else {
        quit_mp_valid_time(world, ctx.uid)
    };

    ChangeWorldToSingleModeRsp {
        retcode: retcode.0,
        quit_mp_valid_time,
        ..ChangeWorldToSingleModeRsp::default()
    }
}

/// The map's leave onto a point. It has no reply of its own, so a refusal answers as a plain leave.
fn on_quit_mp_and_trans_to_point(
    world: &mut World,
    ctx: &HandlerCtx,
    req: QuitMpAndTransToPointReq,
) {
    // Staying makes no new entry, so a kept spot would wait for the next login.
    let stays = matches!(can_back(world, ctx.player), Ok(Back::Stay));
    let retcode = back(world, ctx);
    if !retcode.is_success() {
        let refused = BackMyWorldRsp { retcode: retcode.0, ..BackMyWorldRsp::default() };
        world.resource_mut::<Outbox>().respond(ctx, refused);
        return;
    }

    if !stays {
        let point = PointId(req.point_id);
        return_at_point(world, ctx.player, SceneId(req.scene_id), point);
    }
}

/// The next entry of the own world lands on the point, if it's unlocked and in a world or room.
fn return_at_point(world: &mut World, player: Entity, scene_id: SceneId, point_id: PointId) {
    // The client sends no point for a plain leave.
    if point_id == PointId(0) {
        return;
    }

    if !is_point_unlocked(world, player, scene_id, point_id) {
        return debug!("{player} returns without scene {scene_id}'s locked point {point_id}");
    }

    match resolve(world, player, &TransferDest::Point { scene_id, point_id }) {
        Ok(Resolved::Here(dest)) if matches!(dest.kind, SceneKind::BigWorld | SceneKind::Room) => {
            set_return_location(world, player, dest.scene_id, dest.pos, dest.rot);
        }
        other => debug!("{player} cannot return at scene {scene_id} point {point_id}: {other:?}"),
    }
}

/// A guest's response goes first, its quit and leave deferred past the flush, and a host's last.
fn back(world: &mut World, ctx: &HandlerCtx) -> Retcode {
    match can_back(world, ctx.player) {
        Ok(Back::Home) => {
            let uid = ctx.uid;
            defer(world, move |cx| {
                go_home(cx, uid, QuitReason::BACK_TO_MY_WORLD)
            });

            Retcode::SUCC
        }
        Ok(Back::QuitHome) => {
            let uid = ctx.uid;
            let back = TransferReason::TeamBack;
            defer(world, move |cx| super::home::leave_home(cx, uid, back));

            Retcode::SUCC
        }
        Ok(Back::Stay) => Retcode::SUCC,
        // Every refusal answers the same code.
        Ok(Back::ToSingle) => match to_single(world, ctx.uid) {
            Ok(()) => Retcode::SUCC,
            Err(_) => Retcode::MP_QUIT_MP_INVALID,
        },
        Err(retcode) => retcode,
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

    kick(world, ctx.uid, target, QuitReason::KICK_BY_HOST);

    rsp(Retcode::SUCC)
}

fn kick(world: &mut World, host: Uid, target: Uid, reason: QuitReason) {
    let kicked = SceneKickPlayerNotify {
        kicker_uid: host.0,
        target_uid: target.0,
        ..SceneKickPlayerNotify::default()
    };

    send(world, Recipient::Player(target), quit(reason));
    send(world, Recipient::World { except: None }, kicked);

    let back = Return {
        uid: target,
        reason: TransferReason::TeamKick,
        from: ArrivalFrom::Elsewhere,
    };

    let home = LeaveReason::Transfer(Target::Own(back));
    defer(world, move |cx| leave_world(cx, target, home));
}

/// Kicks `target` for world-scene's transfer guard, once the kick check passes.
pub(crate) fn kick_by_play(world: &mut World, target: Uid) {
    let owner = world.resource::<WorldState>().owner;
    if let Err(retcode) = can_kick(world, owner, target) {
        return debug!("the transfer guard cannot kick {target}: {retcode:?}");
    }

    kick(world, owner, target, QuitReason::KICK_BY_PLAY);
}

/// Blocks `uid` from co-op for `seconds` (0 lifts it), kicking its guests or sending it home.
pub(crate) fn mp_block(world: &mut World, player: Entity, uid: Uid, seconds: u32) {
    if seconds == 0 {
        world.entity_mut(player).insert(MpBlock(0));
        return;
    }

    let now = u32::try_from(world.resource::<WallClock>().now().as_secs()).unwrap_or(u32::MAX);
    let end = now.saturating_add(seconds);
    world.entity_mut(player).insert(MpBlock(end));

    let matching = world
        .get::<MatchState>(player)
        .is_some_and(|state| !state.is_idle());
    on_team_started(world, uid);

    let owner = *world.resource::<WorldOwner>();
    let guests: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(guest, _)| guest)
        .filter(|guest| *guest != owner.uid)
        .collect();
    let in_big_world = owner.kind == WorldKind::Big;
    let interrupted = matching || (in_big_world && !guests.is_empty());
    if in_big_world && uid == owner.uid {
        for guest in guests {
            kick(world, uid, guest, QuitReason::KICK_BY_HOST_BLOCK);
        }
    } else if in_big_world {
        defer(world, move |cx| go_home(cx, uid, QuitReason::BE_BLOCKED));
    }

    // Official notifies only a block that interrupted something.
    if interrupted {
        let notify = MpBlockNotify { end_time: end, ..MpBlockNotify::default() };
        send(world, Recipient::Player(uid), notify);
    }
}

/// The host asked for single mode with guests here.
#[derive(Resource, Debug)]
struct QuitMpPending;

/// Runtime only: the host's leave reason while its dissolve sends each guest home.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Dissolving(pub LeaveReason);

/// Called by `leave_world` before the host is extracted, sending each guest home first.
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

    // The host is punished first, while its guests still stay.
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    if !reason.forgives_quit() {
        crate::seam::activity::bounce_conjuring::punish_host(cx.world, host);
    }

    cx.world.insert_resource(Dissolving(reason));
    for guest in guests {
        go_home(cx, guest, quit);
    }

    cx.world.remove_resource::<Dissolving>();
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
    PlayerQuitFromMpNotify { reason, ..PlayerQuitFromMpNotify::default() }
}

/// Turns single at once when alone, else kicks every guest first.
pub(crate) fn to_single(world: &mut World, host: Uid) -> Result<(), Retcode> {
    let now = world.resource::<WallClock>().now();
    match quit_mp(world, now)? {
        QuitMp::Now => quit_now(world, host),
        QuitMp::AfterKicking(guests) => {
            for guest in guests {
                kick(world, host, guest, QuitReason::KICK_BY_HOST_LOGOUT);
            }

            world.insert_resource(QuitMpPending);
        }
    }

    Ok(())
}

/// Nothing closes the session: the client reconnects on its own.
fn quit_now(world: &mut World, host: Uid) {
    set_mode(world, WorldMode::Single);
    notify_mp_mode(world, Recipient::World { except: None });
    open_shen_world_gadget::play::on_quit_mp_mode(world);
    #[cfg(feature = "world-play")]
    open_shen_world_play::scene_play::on_quit_mp_mode(world);
    #[cfg(feature = "world-play")]
    open_shen_world_play::gallery::on_quit_mp_mode(world, host);

    let host = Recipient::Player(host);
    send(world, host.clone(), quit(QuitReason::HOST_NO_OTHER_PLAYER));
    let reconnect = ClientReconnectNotify {
        reason: ClientReconnectReason::QUIT_MP,
        ..ClientReconnectNotify::default()
    };

    send(world, host, reconnect);
}

/// After `uid` left `key`: a guest's leave line, or an unentered one's facts, fields grown back.
pub(crate) fn left(world: &mut World, key: WorldKey, uid: Uid) {
    if key.kind != WorldKind::Big {
        return;
    }

    // The idle world is reused on the owner's next login, so it must not wake up multiplayer.
    if key.owner == uid {
        world.remove_resource::<QuitMpPending>();
        if world.contains_resource::<WorldState>() {
            set_mode(world, WorldMode::Single);
        }

        return;
    }

    // A leave line follows only a world enter, and an unentered slot waits for its timer.
    if left_unentered(world, uid) {
        refresh_facts(world);
        rescale_monsters(world);
    } else {
        emit(world, PlayerLeftWorld { host: key.owner, uid });
        if !world.resource::<PlayerIndex>().is_empty() {
            let line = hint(world, uid, Hint::LeaveWorld);
            send(world, Recipient::World { except: None }, line);
        }
    }

    let players: Vec<(Uid, Entity)> = world.resource::<PlayerIndex>().iter().collect();
    for (_, player) in players {
        let team = selected_avatars(world, player);
        if let Some(grown) = grow_field(world, player, &team) {
            share_grown_field(world, player, &grown);
        }
    }

    finish_quit(world, key.owner);
}

/// A pending quit ends once the host is alone.
fn finish_quit(world: &mut World, host: Uid) {
    let index = world.resource::<PlayerIndex>();
    let alone = index.len() == 1 && index.get(host).is_some();
    if !alone || world.remove_resource::<QuitMpPending>().is_none() {
        return;
    }

    let now = world.resource::<WallClock>().now();
    match quit_mp(world, now) {
        Ok(QuitMp::Now) => quit_now(world, host),
        refused => debug!("{host}'s world stays multiplayer: {refused:?}"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::WorldKind;
    use open_shen_proto::game::player_quit_from_mp_notify::QuitReason;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_transport::proto::transfer_target;
    use open_shen_transport::tunnel::{CloseReason, OutboundBatch};
    use open_shen_world_scene::enter::{ScenePresence, TransferReason};
    use open_shen_world_scene::team::{CurrentAvatar, OnField, on_field};
    use open_shen_world_scene::world::{WorldMode, WorldState, set_mode};

    use open_shen_ecs::prelude::{ActiveTeam, GameData, ObjectGuid, PlayerCard, WallClock};
    use open_shen_player_core::scene_progress::unlock_point;
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_player_core::team::{TeamId, TeamPreset, Teams};
    use open_shen_proto::game::PlayerPreEnterMpNotify;
    use open_shen_proto::game::player_apply_enter_mp_result_notify::Reason;
    use open_shen_proto::game::player_pre_enter_mp_notify::State;
    use open_shen_proto::game::{
        EnterSceneReadyReq, PlayerApplyEnterMpReq, PlayerLoginReq, PlayerLogoutReq,
        SceneInitFinishReq, scene_entity_info,
    };
    use open_shen_resources::{ScenePoint, ScenePoints};
    use open_shen_types::{ClientSeq, EntityCategory, EntityId, SceneType, UnixMillis, Vec3};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::movement::location::{PlayerLocation, SavedPresence};

    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::prelude::Registry;
    use open_shen_proto::game::OnlinePlayerInfo;

    use super::*;
    use crate::coop::PlayerLeftWorld;
    use crate::coop::admit::{AllowedGuests, big};
    use crate::coop::chat::{Hint, hint};
    use crate::coop::judge::{Judgement, agree_slots, host_judges};
    use crate::coop::testing::{self, Coop, GUEST, HOST, NOW};
    use crate::runtime::testing::Sent;
    use crate::seam::facts::tests::{ELECTRO, HYDRO, PYRO, PYRO_TWO, obtained, resonance_pack};

    const KEY: WorldKey = WorldKey { kind: WorldKind::Big, owner: HOST };

    fn host_and_guests(guests: &[Uid]) -> (Arc<Registry>, World) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        for uid in guests {
            testing::player(&mut world, &registry, *uid, SceneKind::BigWorld);
        }

        set_mode(&mut world, WorldMode::Multi);

        (registry, world)
    }

    /// Extracts `uid` as the leave does, then runs `left` and returns what that queued.
    fn leave(world: &mut World, registry: &Registry, uid: Uid) -> Vec<(Recipient, Packet)> {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        registry.extract_player(world, uid).unwrap();
        if world.get_entity(player).is_ok() {
            world.despawn(player);
        }

        testing::sent(world);
        left(world, KEY, uid);

        testing::sent(world)
    }

    fn quits(sent: &[(Recipient, Packet)]) -> Vec<(Recipient, QuitReason)> {
        sent.iter()
            .filter_map(|(to, packet)| match packet {
                Packet::PlayerQuitFromMpNotify(notify) => Some((to.clone(), notify.reason)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_last_guest_leaving_keeps_the_world_multi_and_posts_each_leave_line() {
        let second = Uid(30002);
        let (registry, mut world) = host_and_guests(&[GUEST, second]);

        let mut lines = Vec::new();
        for uid in [GUEST, second] {
            lines.push(leave(&mut world, &registry, uid));
        }

        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
        let everyone = Recipient::World { except: None };
        for (sent, uid) in lines.iter().zip([GUEST, second]) {
            let line = hint(&world, uid, Hint::LeaveWorld);
            assert_eq!(sent, &[(everyone.clone(), line.into())]);
        }

        let left_world = testing::emitted::<PlayerLeftWorld>(&mut world, &registry);
        let expected = [GUEST, second].map(|uid| PlayerLeftWorld { host: HOST, uid });
        assert_eq!(left_world, expected);
    }

    fn players_seen_by_host(world: &World) -> u32 {
        let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
        world.get::<WorldFacts>(host).unwrap().players
    }

    /// `GUEST`, named "Guest", arrived in the host's world at `NOW`.
    fn arrived_guest(world: &mut World) -> Entity {
        let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
        world.get_mut::<PlayerCard>(guest).unwrap().0.nickname = "Guest".into();
        crate::coop::arrived(world, GUEST);
        testing::sent(world);

        guest
    }

    /// The pre-enter notifies the timers due `secs` after `NOW` queued.
    fn at(world: &mut World, secs: u64) -> Vec<(Recipient, Packet)> {
        world.insert_resource(WallClock::new(UnixMillis(NOW.0 + secs * 1000)));
        open_shen_ecs::prelude::fire_due(world, &mut |_| {});
        let mut sent = testing::sent(world);
        sent.retain(|(_, packet)| packet.kind() == MessageKind::PlayerPreEnterMpNotify);

        sent
    }

    fn timed_out() -> Vec<(Recipient, Packet)> {
        let timeout = PlayerPreEnterMpNotify {
            uid: GUEST.0,
            nickname: "Guest".into(),
            state: State::TIMEOUT,
            ..PlayerPreEnterMpNotify::default()
        };
        let others = Recipient::World { except: Some(GUEST) };

        vec![(others, timeout.into())]
    }

    #[test]
    fn a_guest_gone_before_its_world_enter_raises_no_leave_and_times_out_after_300_s() {
        let (registry, mut world) = host_and_guests(&[GUEST]);
        let guest = arrived_guest(&mut world);
        world.entity_mut(guest).remove::<ScenePresence>();
        assert_eq!(players_seen_by_host(&world), 2);

        let sent = leave(&mut world, &registry, GUEST);

        assert_eq!(sent, []);
        let left_world = testing::emitted::<PlayerLeftWorld>(&mut world, &registry);
        assert_eq!(left_world, []);
        assert_eq!(players_seen_by_host(&world), 1);
        assert_eq!(at(&mut world, 299), []);
        assert_eq!(at(&mut world, 300), timed_out());
    }

    #[test]
    fn a_guest_still_unentered_after_300_s_times_out_and_leaves_without_a_leave_line() {
        let (registry, mut world) = host_and_guests(&[GUEST]);
        let guest = arrived_guest(&mut world);

        assert_eq!(at(&mut world, 300), timed_out());
        crate::coop::admit::entered(&mut world, guest);
        assert_eq!(testing::sent(&mut world), []);

        assert_eq!(leave(&mut world, &registry, GUEST), []);
        let left_world = testing::emitted::<PlayerLeftWorld>(&mut world, &registry);
        assert_eq!(left_world, []);
        assert_eq!(at(&mut world, 600), []);
    }

    #[test]
    fn a_guest_arriving_again_gets_a_fresh_300_s_slot() {
        let (registry, mut world) = host_and_guests(&[GUEST]);
        arrived_guest(&mut world);
        leave(&mut world, &registry, GUEST);
        at(&mut world, 200);

        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        arrived_guest(&mut world);

        assert_eq!(at(&mut world, 300), []);
        assert_eq!(at(&mut world, 500), timed_out());
    }

    /// `HOST` with a four-avatar team, only the first two on the field and the first current.
    fn cut_host_field(world: &mut World) -> (Entity, Vec<Entity>) {
        world.insert_resource(GameData(resonance_pack()));
        let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
        let team = obtained(world, host, &[PYRO, PYRO_TWO, HYDRO, ELECTRO]);
        let preset = TeamPreset {
            avatars: team
                .iter()
                .map(|avatar| world.get::<ObjectGuid>(*avatar).unwrap().0)
                .collect(),
            ..TeamPreset::default()
        };

        let teams = Teams {
            presets: [(TeamId::FIRST, preset)].into(),
            current: TeamId::FIRST,
            ..Teams::default()
        };

        world.entity_mut(host).insert(teams);
        for (slot, avatar) in (0..).zip(&team[..2]) {
            let weapon_id = EntityId::new(EntityCategory::Weapon, u32::from(slot) + 1).unwrap();
            world
                .entity_mut(*avatar)
                .insert(OnField { slot, weapon_id });
        }

        world.entity_mut(team[0]).insert(CurrentAvatar);
        let active = ActiveTeam { avatars: team.clone(), current: team[0] };
        world.entity_mut(host).insert(active);

        (host, team)
    }

    #[test]
    fn a_field_cut_while_a_guest_was_on_its_way_grows_back_when_it_never_enters() {
        let (registry, mut world) = host_and_guests(&[GUEST]);
        crate::coop::arrived(&mut world, GUEST);
        let (host, team) = cut_host_field(&mut world);

        leave(&mut world, &registry, GUEST);

        assert_eq!(on_field(&world, host), team);
    }

    #[test]
    fn a_lone_host_going_single_is_told_then_sent_to_reconnect() {
        let (_, mut world) = host_and_guests(&[]);
        testing::sent(&mut world);

        assert_eq!(to_single(&mut world, HOST), Ok(()));

        let sent = testing::sent(&mut world);
        let kinds: Vec<MessageKind> = sent.iter().map(|(_, packet)| packet.kind()).collect();
        let order = [
            MessageKind::WorldDataNotify,
            MessageKind::PlayerQuitFromMpNotify,
            MessageKind::ClientReconnectNotify,
        ];
        assert_eq!(kinds, order);
        let everyone = Recipient::World { except: None };
        assert_eq!(testing::mp_flags(&sent), [(everyone, Some(0))]);
        let host = Recipient::Player(HOST);
        assert_eq!(
            quits(&sent),
            [(host.clone(), QuitReason::HOST_NO_OTHER_PLAYER)]
        );
        let reconnect = ClientReconnectNotify {
            reason: ClientReconnectReason::QUIT_MP,
            ..ClientReconnectNotify::default()
        };

        assert_eq!(sent[2], (host, reconnect.into()));
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Single);
    }

    /// The fixture's scene 3 waypoint, and where it lets a player out.
    const WAYPOINT: PointId = PointId(1);
    const WAYPOINT_EXIT: Vec3 = Vec3::new(101.0, 200.0, -300.0);

    fn quit_to_waypoint(world: &mut World, uid: Uid) {
        quit_to(world, uid, SceneId(3));
    }

    /// Leaves for the point `WAYPOINT` names in `scene_id`.
    fn quit_to(world: &mut World, uid: Uid, scene_id: SceneId) {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        let ctx = HandlerCtx {
            uid,
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        let req = QuitMpAndTransToPointReq {
            scene_id: scene_id.0,
            point_id: WAYPOINT.0,
            ..QuitMpAndTransToPointReq::default()
        };

        on_quit_mp_and_trans_to_point(world, &ctx, req);
    }

    fn return_spot(world: &World, uid: Uid) -> Option<(SceneId, Vec3)> {
        let player = world.resource::<PlayerIndex>().get(uid)?;
        let saved = world.get::<SavedPresence>(player)?;

        saved
            .prev_scene
            .filter(|_| saved.resume_at_prev)
            .map(|scene| (scene, saved.prev_pos))
    }

    #[test]
    fn leaving_co_op_for_an_unlocked_point_returns_a_guest_and_a_host_at_it() {
        for uid in [GUEST, HOST] {
            let guests: &[Uid] = if uid == GUEST { &[GUEST] } else { &[] };
            let (_registry, mut world) = host_and_guests(guests);
            let player = world.resource::<PlayerIndex>().get(uid).unwrap();
            assert!(unlock_point(&mut world, player, SceneId(3), WAYPOINT));

            quit_to_waypoint(&mut world, uid);

            assert_eq!(return_spot(&world, uid), Some((SceneId(3), WAYPOINT_EXIT)));
        }
    }

    #[test]
    fn a_player_already_alone_keeps_no_return_spot_for_its_next_login() {
        let (_registry, mut world) = host_and_guests(&[]);
        set_mode(&mut world, WorldMode::Single);
        let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
        assert!(unlock_point(&mut world, host, SceneId(3), WAYPOINT));

        quit_to_waypoint(&mut world, HOST);

        assert_eq!(return_spot(&world, HOST), None);
    }

    #[test]
    fn leaving_co_op_for_a_locked_point_still_leaves_and_keeps_the_own_spot() {
        let (_registry, mut world) = host_and_guests(&[]);

        quit_to_waypoint(&mut world, HOST);

        assert_eq!(return_spot(&world, HOST), None);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Single);
    }

    #[test]
    fn leaving_co_op_for_a_dungeon_scenes_open_point_keeps_the_own_spot() {
        let (_registry, mut world) = host_and_guests(&[]);
        let open = ScenePoint { unlocked: true, ..ScenePoint::default() };
        let points = ScenePoints { points: [(WAYPOINT, open)].into() };
        testing::lay_points(
            &mut world,
            testing::DUNGEON_SCENE,
            SceneType::Dungeon,
            points,
        );

        quit_to(&mut world, HOST, testing::DUNGEON_SCENE);

        assert_eq!(return_spot(&world, HOST), None);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Single);
    }

    #[test]
    fn a_host_with_guests_kicks_them_and_goes_single_once_the_last_has_left() {
        let second = Uid(30002);
        let (registry, mut world) = host_and_guests(&[GUEST, second]);
        testing::sent(&mut world);

        assert_eq!(to_single(&mut world, HOST), Ok(()));

        let sent = testing::sent(&mut world);
        let kinds: Vec<MessageKind> = sent.iter().map(|(_, packet)| packet.kind()).collect();
        let each = [
            MessageKind::PlayerQuitFromMpNotify,
            MessageKind::SceneKickPlayerNotify,
        ];
        assert_eq!(kinds, each.repeat(2));
        let kicked = quits(&sent);
        let expected =
            [GUEST, second].map(|uid| (Recipient::Player(uid), QuitReason::KICK_BY_HOST_LOGOUT));
        assert_eq!(kicked, expected);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
        let first = leave(&mut world, &registry, GUEST);
        assert!(testing::mp_flags(&first).is_empty());
        let last = leave(&mut world, &registry, second);
        let everyone = Recipient::World { except: None };
        assert_eq!(testing::mp_flags(&last), [(everyone, Some(0))]);
        let host = Recipient::Player(HOST);
        assert_eq!(quits(&last), [(host, QuitReason::HOST_NO_OTHER_PLAYER)]);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Single);
    }

    #[test]
    fn a_guest_that_cannot_be_kicked_keeps_the_world_multi() {
        let (registry, mut world) = host_and_guests(&[]);
        testing::player(&mut world, &registry, GUEST, SceneKind::Dungeon);
        testing::sent(&mut world);

        assert_eq!(
            to_single(&mut world, HOST),
            Err(Retcode::DUNGEON_CANNOT_KICK)
        );

        assert!(testing::sent(&mut world).is_empty());
        leave(&mut world, &registry, GUEST);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
    }

    #[test]
    fn the_lone_host_leaving_turns_its_world_single_and_drops_a_pending_quit() {
        let (registry, mut world) = host_and_guests(&[]);
        world.insert_resource(QuitMpPending);

        let sent = leave(&mut world, &registry, HOST);

        assert!(sent.is_empty());
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Single);
        assert!(!world.contains_resource::<QuitMpPending>());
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
    async fn a_blocked_guest_goes_home_still_blocked_and_cannot_apply_again() {
        let mut coop = Coop::joined().await;
        let end = coop
            .on(HOST, |world| {
                let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
                mp_block(world, guest, GUEST, 60);
                world.get::<MpBlock>(guest).unwrap().0
            })
            .await;

        let (target, blob, version) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.arrive(10, GUEST, target, (blob, version)).await;
        let apply = PlayerApplyEnterMpReq {
            target_uid: HOST.0,
            ..PlayerApplyEnterMpReq::default()
        };
        let last = MessageKind::PlayerApplyEnterMpRsp;
        let Packet::PlayerApplyEnterMpRsp(rsp) = coop.request(10, apply.into(), last).await else {
            unreachable!("request stops at the response");
        };

        assert_eq!((rsp.retcode, rsp.param), (Retcode::MP_IS_BLOCK.0, end));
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
        assert_eq!(mode(&coop).await, WorldMode::Multi);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_guests_single_mode_request_sends_it_home_after_the_response() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(9, ChangeWorldToSingleModeReq::default().into(), 10);
        let last = MessageKind::PlayerQuitFromMpNotify;
        let packets = coop.harness.gate.packets_until(9, last).await;
        let rsp = packets.iter().find_map(|packet| match packet {
            Packet::ChangeWorldToSingleModeRsp(rsp) => Some(rsp.retcode),
            _ => None,
        });

        assert_eq!(rsp, Some(Retcode::SUCC.0));
        assert_eq!(quit_reason(&packets), Some(QuitReason::BACK_TO_MY_WORLD));
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_leaving_guest_is_told_what_its_scene_leave_sent_it_before_it_moves_on() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(9, ChangeWorldToSingleModeReq::default().into(), 10);
        let quit = MessageKind::PlayerQuitFromMpNotify;
        coop.harness.gate.packets_until(9, quit).await;

        let last = MessageKind::SceneEntityDisappearNotify;
        let packets = coop.harness.gate.packets_until(9, last).await;

        let Some(Packet::SceneEntityDisappearNotify(gone)) = packets.last() else {
            unreachable!()
        };

        assert!(!gone.entity_list.is_empty());
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_hosts_single_mode_request_kicks_the_guest_then_turns_the_world_single() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(7, ChangeWorldToSingleModeReq::default().into(), 10);
        let (mut retcode, mut quit) = (None, None);
        while retcode.is_none() || quit.is_none() {
            match coop.harness.gate.next_sent().await {
                Sent::Packet(7, Packet::ChangeWorldToSingleModeRsp(rsp), _) => {
                    retcode = Some(rsp.retcode);
                }
                Sent::Packet(9, Packet::PlayerQuitFromMpNotify(notify), _) => {
                    quit = Some(notify.reason);
                }
                _ => {}
            }
        }

        assert_eq!(retcode, Some(Retcode::SUCC.0));
        assert_eq!(quit, Some(QuitReason::KICK_BY_HOST_LOGOUT));

        let (target, _, _) = coop.transferred(9, GUEST).await;

        assert_eq!(target.target, home());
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
    async fn a_kicked_guest_arrives_in_its_own_world_as_team_kick() {
        let mut coop = Coop::joined().await;
        let kick = SceneKickPlayerReq {
            target_uid: GUEST.0,
            ..SceneKickPlayerReq::default()
        };

        coop.harness.gate.send_packet(7, kick.into(), 10);

        let (target, blob, version) = coop.transferred(9, GUEST).await;
        let packets = coop.arrive(10, GUEST, target, (blob, version)).await;

        let reason = packets.iter().find_map(|packet| match packet {
            Packet::PlayerEnterSceneNotify(notify) => Some(notify.enter_reason),
            _ => None,
        });

        assert_eq!(reason, Some(TransferReason::TeamKick.code()));
        assert_eq!(coop.harness.world(GUEST.0).key(), big(GUEST));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_hosts_back_my_world_kicks_the_guest_then_turns_the_world_single() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(7, BackMyWorldReq::default().into(), 10);
        let (mut retcode, mut quit) = (None, None);
        while retcode.is_none() || quit.is_none() {
            match coop.harness.gate.next_sent().await {
                Sent::Packet(7, Packet::BackMyWorldRsp(rsp), _) => retcode = Some(rsp.retcode),
                Sent::Packet(9, Packet::PlayerQuitFromMpNotify(notify), _) => {
                    quit = Some(notify.reason);
                }
                _ => {}
            }
        }

        assert_eq!(retcode, Some(Retcode::SUCC.0));
        assert_eq!(quit, Some(QuitReason::KICK_BY_HOST_LOGOUT));

        let (target, _, _) = coop.transferred(9, GUEST).await;

        assert_eq!(target.target, home());
        assert_eq!(mode(&coop).await, WorldMode::Single);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_host_reconnecting_after_single_mode_logs_in_to_a_single_world() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(7, BackMyWorldReq::default().into(), 10);
        coop.transferred(9, GUEST).await;

        let packets = coop.relogin(10, HOST).await;

        let entered = testing::entered(&packets);
        assert_eq!(
            entered.map(|(retcode, scene, _)| (retcode, scene)),
            Some((Retcode::SUCC.0, 3))
        );
        let token = packets.iter().find_map(|packet| match packet {
            Packet::PlayerEnterSceneNotify(notify) => Some(notify.enter_scene_token),
            _ => None,
        });

        let token = token.unwrap();
        for request in [
            Packet::from(EnterSceneReadyReq {
                enter_scene_token: token,
                ..EnterSceneReadyReq::default()
            }),
            Packet::from(SceneInitFinishReq {
                enter_scene_token: token,
                ..SceneInitFinishReq::default()
            }),
        ] {
            coop.harness.gate.send_packet(10, request, 3);
        }

        let last = MessageKind::SceneInitFinishRsp;
        let burst = coop.harness.gate.packets_until(10, last).await;
        let to_host: Vec<(Recipient, Packet)> = burst
            .into_iter()
            .map(|packet| (Recipient::Player(HOST), packet))
            .collect();
        let host = Recipient::Player(HOST);
        assert_eq!(testing::mp_flags(&to_host), [(host, Some(0))]);
        assert_eq!(mode(&coop).await, WorldMode::Single);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_lone_hosts_held_relogin_keeps_the_world_multiplayer() {
        let mut coop = Coop::joined().await;
        coop.harness
            .gate
            .send_packet(9, BackMyWorldReq::default().into(), 10);
        coop.transferred(9, GUEST).await;

        let mut close = OutboundBatch::default();
        close.session_close(coop.harness.gate.key(7).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(close).unwrap();
        coop.pass(1).await;

        let packets = coop.relogin(10, HOST).await;
        coop.placed(10, &packets).await;
        assert_eq!(mode(&coop).await, WorldMode::Multi);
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
                host_judges(world, HOST, Uid(40003), &OnlinePlayerInfo::default(), now),
                agree_slots(world, now),
            )
        });

        let full = (
            true,
            Judgement::Refuse(Reason::ALLOW_ENTER_PLAYER_FULL),
            Err(Retcode::MP_ALLOW_ENTER_PLAYER_FULL),
        );
        assert_eq!(held.await, full);
        coop.pass(11).await;
        let gone = coop.on(HOST, |world| {
            let present = world.resource::<PlayerIndex>().get(GUEST).is_some();
            (present, world.resource::<WorldState>().mode)
        });

        assert_eq!(gone.await, (false, WorldMode::Multi));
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

    /// The guest's player, its team on the field, the ids of those shown in sight and its spot.
    fn guest_here(world: &mut World) -> (Entity, Vec<Entity>, Vec<u32>, Vec3) {
        let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
        let team = on_field(world, guest);
        let shown = team
            .iter()
            .filter(|avatar| world.get::<CurrentAvatar>(**avatar).is_some())
            .map(|avatar| world.get::<InScene>(*avatar).unwrap().id.raw())
            .collect();
        let pos = world.get::<PlayerLocation>(guest).unwrap().pos;

        (guest, team, shown, pos)
    }

    /// A game that crashed leaves its session open until KCP's idle timeout.
    #[tokio::test(start_paused = true)]
    async fn a_guest_logging_in_over_its_open_session_is_seen_once_where_it_stood() {
        let mut coop = Coop::joined().await;
        let stood = Vec3::new(4.0, 5.0, 6.0);
        let before = coop.on(HOST, move |world| {
            let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
            let mut location = world.get_mut::<PlayerLocation>(guest).unwrap();
            (location.pos, location.last_valid_pos) = (stood, stood);
            guest_here(world)
        });
        let before = before.await;
        let mut seen = BTreeSet::from_iter(before.2.clone());

        coop.harness.gate.open_login(10, GUEST.0, 10);
        let login = PlayerLoginReq { client_token: 10, ..PlayerLoginReq::default() };
        coop.harness.gate.send_packet(10, login.into(), 0);
        coop.harness.node.commit().await;
        let mut old_session = None;
        let mut retcode = None;
        loop {
            match coop.harness.gate.next_sent().await {
                Sent::Closed(9, reason) => old_session = Some(reason),
                Sent::Packet(7, packet, _) => watch_guest(&mut seen, packet),
                Sent::Packet(10, Packet::PlayerLoginRsp(rsp), _) => retcode = Some(rsp.retcode),
                Sent::Packet(10, Packet::PlayerEnterSceneNotify(notify), _) => {
                    coop.send_entry(10, notify.enter_scene_token);
                }
                Sent::Packet(10, Packet::PostEnterSceneRsp(_), _) => break,
                _ => {}
            }
        }
        let after = coop.on(HOST, guest_here).await;

        assert_eq!(retcode, Some(Retcode::SUCC.0));
        assert_eq!(old_session, Some(CloseReason::ServerRelogin));
        assert_eq!((after.0, after.1, after.3), (before.0, before.1, stood));
        assert_eq!(after.2.len(), 1);
        assert_eq!(seen, BTreeSet::from_iter(after.2));
        coop.shutdown().await;
    }

    /// Keeps `seen` to the guest's avatars the host's client still shows.
    fn watch_guest(seen: &mut BTreeSet<u32>, packet: Packet) {
        match packet {
            Packet::SceneEntityDisappearNotify(notify) => {
                seen.retain(|id| !notify.entity_list.contains(id));
            }
            Packet::SceneEntityAppearNotify(notify) => {
                for entity in notify.entity_list {
                    if let Some(scene_entity_info::Entity::Avatar(avatar)) = entity.entity
                        && avatar.uid == GUEST.0
                    {
                        seen.insert(entity.entity_id);
                    }
                }
            }
            _ => {}
        }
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
        // Unanswered saves back off up to a minute, and the guest's kick save would wait it out.
        let hold = Duration::from_secs(110);
        coop.harness.dbgate.write_saves_for(hold).await;
        assert!(coop.none(9, MessageKind::PlayerQuitFromMpNotify).await);
        assert_eq!(coop.harness.world(GUEST.0).key(), big(HOST));
        // Stops a second short of the kick, so `transferred` gets the guest's kick save.
        let tail = Duration::from_secs(8);
        coop.harness.dbgate.write_saves_for(tail).await;
        let last = MessageKind::PlayerQuitFromMpNotify;
        let packets = coop.harness.gate.packets_until(9, last).await;
        assert_eq!(quit_reason(&packets), Some(QuitReason::KICK_BY_HOST_LOGOUT));
        let (target, _, _) = coop.transferred(9, GUEST).await;
        assert_eq!(target.target, home());
        coop.shutdown().await;
    }
}
