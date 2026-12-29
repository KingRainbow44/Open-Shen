//! Applying to join a host's world: the guest's request, the host's verdict and the result.

pub(super) mod matchjoin;
pub(super) mod playstation;

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::{
    Clock, Component, Entity, Fired, HandlerCtx, Outbox, PlayerCard, PlayerIndex, Recipient,
    Registrar, Repeat, Resource, TimerSpec, WallClock, World, schedule, send,
};
use open_shen_proto::Packet;
use open_shen_proto::game::player_apply_enter_mp_result_notify::Reason;
use open_shen_proto::game::{
    GetPlayerMpModeAvailabilityReq, GetPlayerMpModeAvailabilityRsp, JoinPlayerSceneReq,
    JoinPlayerSceneRsp, OnlinePlayerInfo, PlayerApplyEnterMpNotify, PlayerApplyEnterMpReq,
    PlayerApplyEnterMpResultNotify, PlayerApplyEnterMpResultReq, PlayerApplyEnterMpResultRsp,
    PlayerApplyEnterMpRsp, Retcode as WireRetcode,
};
use open_shen_transport::catalogue::{game, node};
use open_shen_transport::proto::{
    ApplyKind, ApplyOutcome, GamePayload, LocatePlayersReq, MpApplyReq, MpApplyResultNotify,
    MpApplyRsp, PlayerPresence,
};
use open_shen_transport::{Context, ServerId};
use open_shen_types::{LifeState, Retcode, Uid, UnixMillis};
use open_shen_world_combat::Life;
use open_shen_world_scene::enter::is_entering;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use super::admit::AllowedGuests;
use super::judge::{
    Judgement, MpRefusal, agree_slots, guest_can_apply, host_judges, host_takes_guests, in_mp_mode,
    mp_block_end, mp_mode_available,
};
use super::{CoopTimes, Target};
use crate::multi::mp::{blacklist, in_closed_scene};
use crate::runtime::{RuntimeEnv, WorldCx, defer};
use crate::save::{LeaveReason, leave_world};

pub(super) const APPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// Runtime only: an apply of this guest is in flight.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applying {
    pub host: Uid,
    pub since: UnixMillis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingApply {
    pub kind: ApplyKind,
    pub reply_game: ServerId,
    pub until: UnixMillis,
}

/// Applies waiting for the host's answer, by applicant.
#[derive(Resource, Debug, Default)]
pub struct ApplyBook(BTreeMap<Uid, PendingApply>);

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_apply);
    r.on_request(on_apply_result);
    r.on_request(on_availability);
    r.on_request(on_join_player_scene);
}

fn on_apply(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerApplyEnterMpReq,
) -> PlayerApplyEnterMpRsp {
    let host = Uid(req.target_uid);
    let rsp = |retcode: Retcode| PlayerApplyEnterMpRsp {
        retcode: retcode.0,
        target_uid: req.target_uid,
        ..PlayerApplyEnterMpRsp::default()
    };

    if let Err(retcode) = guest_can_apply(world, ctx.player, host) {
        let end = mp_block_end(world, ctx.player).filter(|_| retcode == Retcode::MP_IS_BLOCK);
        return PlayerApplyEnterMpRsp { param: end.unwrap_or_default(), ..rsp(retcode) };
    }

    let since = world.resource::<WallClock>().now();
    world
        .entity_mut(ctx.player)
        .insert(Applying { host, since });
    let window = times(world).applying_window;
    after(world, ctx.player, window, since.0, applying_ended);

    let notify = PlayerApplyEnterMpNotify {
        src_player_info: applicant_card(world, ctx.player),
        ..PlayerApplyEnterMpNotify::default()
    };

    let notify = GamePayload::from_packet(&notify.into());
    let guest = ctx.uid;
    defer(world, move |cx| {
        let env = cx.env().clone();
        cx.env()
            .login
            .spawn(async move { apply_to_host(&env, guest, host, notify).await });
    });

    rsp(Retcode::SUCC)
}

/// Ends the applying window, and a newer apply's window is its own.
fn applying_ended(world: &mut World, fired: Fired) {
    let still = world
        .get::<Applying>(fired.owner)
        .is_some_and(|applying| applying.since.0 == fired.payload);
    if still {
        world.entity_mut(fired.owner).remove::<Applying>();
    }
}

/// Only the player's own availability counts, so a host with guests still reads 0.
fn on_availability(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetPlayerMpModeAvailabilityReq,
) -> GetPlayerMpModeAvailabilityRsp {
    let refusal = mp_mode_available(world, ctx.player)
        .err()
        .unwrap_or(MpRefusal { retcode: Retcode::SUCC, params: Vec::new() });

    GetPlayerMpModeAvailabilityRsp {
        mp_ret: refusal.retcode.0,
        param_list: refusal.params,
        ..GetPlayerMpModeAvailabilityRsp::default()
    }
}

/// Every join is a transfer: answers `JOIN_OTHER_WAIT`, then the guest's session moves.
fn on_join_player_scene(
    world: &mut World,
    ctx: &HandlerCtx,
    req: JoinPlayerSceneReq,
) -> JoinPlayerSceneRsp {
    let target = Uid(req.target_uid);
    let retcode = match current_avatar_alive(world, ctx.player) {
        // A self target is refused: it would leave a duel here.
        Ok(()) if target == ctx.uid => WireRetcode::FAIL,
        Ok(()) => {
            let guest = ctx.uid;
            let join = LeaveReason::Transfer(Target::Player(target));
            // Deferred, so this response reaches the guest before its session moves.
            defer(world, move |cx| leave_world(cx, guest, join));
            WireRetcode::JOIN_OTHER_WAIT
        }
        Err(retcode) => retcode,
    };

    JoinPlayerSceneRsp {
        retcode: retcode.0,
        ..JoinPlayerSceneRsp::default()
    }
}

fn current_avatar_alive(world: &World, player: Entity) -> Result<(), WireRetcode> {
    let avatar = current_avatar(world, player).ok_or(WireRetcode::CAN_NOT_FIND_AVATAR)?;
    let dead = world
        .get::<Life>(avatar)
        .is_some_and(|life| life.state != LifeState::Alive);
    if dead {
        return Err(WireRetcode::AVATAR_NOT_ALIVE);
    }

    Ok(())
}

/// The owner's answer, and an agreed apply that no longer fits keeps its entry.
fn on_apply_result(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerApplyEnterMpResultReq,
) -> PlayerApplyEnterMpResultRsp {
    let rsp = |retcode: Retcode| PlayerApplyEnterMpResultRsp {
        retcode: retcode.0,
        apply_uid: req.apply_uid,
        is_agreed: req.is_agreed,
        ..PlayerApplyEnterMpResultRsp::default()
    };

    if let Some(end) = mp_block_end(world, ctx.player) {
        return PlayerApplyEnterMpResultRsp { param: end, ..rsp(Retcode::MP_IS_BLOCK) };
    }

    let closed = in_closed_scene(world, ctx.player);
    // Answers 0 and judges nothing, so the apply runs out with `SYSTEM_JUDGE`.
    if !closed && mp_mode_available(world, ctx.player).is_err() {
        return rsp(Retcode::SUCC);
    }

    if ctx.uid != world.resource::<WorldState>().owner {
        return rsp(Retcode::MP_PLAYER_NOT_ENTERABLE);
    }

    let applicant = Uid(req.apply_uid);
    let pending = world
        .get_resource::<ApplyBook>()
        .and_then(|book| book.0.get(&applicant).copied());
    let Some(pending) = pending else {
        return rsp(Retcode::FAIL);
    };

    let now = world.resource::<WallClock>().now();
    let locked = req.is_agreed && closed;
    if req.is_agreed && !locked {
        // Any refusal answers `MP_PLAYER_NOT_ENTERABLE`, whatever the inner code was.
        let fits = host_takes_guests(world, ctx.player)
            .map_err(|_| Retcode::MP_PLAYER_NOT_ENTERABLE)
            .and_then(|()| agree_slots(world, now));
        if let Err(retcode) = fits {
            return rsp(retcode);
        }

        let until = now.saturating_add(times(world).enter_ttl);
        world
            .get_resource_or_init::<AllowedGuests>()
            .allow(applicant, until);
    }

    // The host entered a closed scene after the apply, so we refuse and name the scene.
    let (retcode, reason) = if locked {
        let retcode = Retcode::MP_SCENE_MP_IS_LOCKED_FIRMAMENT;
        (retcode, Reason::SCENE_CANNOT_ENTER)
    } else {
        (Retcode::SUCC, Reason::PLAYER_JUDGE)
    };

    world.resource_mut::<ApplyBook>().0.remove(&applicant);
    let result = MpApplyResultNotify {
        kind: pending.kind,
        applicant_uid: applicant.0,
        target_uid: ctx.uid.0,
        agreed: req.is_agreed && !locked,
        reason: reason_code(reason),
        target_nickname: nickname(world, ctx.player),
        ..MpApplyResultNotify::default()
    };

    publish_later(world, pending.reply_game, result);

    rsp(retcode)
}

/// Dropped after `apply_ttl` with a refusal, on the world root so a host's leave can't strand it.
fn pending_expired(world: &mut World, fired: Fired) {
    let Ok(applicant) = u32::try_from(fired.payload).map(Uid) else {
        return;
    };

    let now = world.resource::<WallClock>().now();
    let expired = world
        .get_resource::<ApplyBook>()
        .and_then(|book| book.0.get(&applicant).copied())
        .filter(|pending| pending.until <= now);
    let Some(pending) = expired else {
        return;
    };

    world.resource_mut::<ApplyBook>().0.remove(&applicant);
    let host = world.resource::<WorldState>().owner;
    debug!("apply of {applicant} to {host} ran out unanswered");
    let player = world.resource::<PlayerIndex>().get(host);
    let refused = MpApplyResultNotify {
        kind: pending.kind,
        applicant_uid: applicant.0,
        target_uid: host.0,
        reason: reason_code(Reason::SYSTEM_JUDGE),
        target_nickname: player
            .map(|player| nickname(world, player))
            .unwrap_or_default(),
        ..MpApplyResultNotify::default()
    };

    publish_later(world, pending.reply_game, refused);
}

/// On the host's game: the host's world judges, or the host is asked.
pub(crate) async fn serve_apply(env: &RuntimeEnv, req: MpApplyReq) -> MpApplyRsp {
    #[cfg(all(feature = "world-home", feature = "feature-home"))]
    if req.kind == ApplyKind::HOME {
        return super::home::apply::serve(env, req).await;
    }

    let host = Uid(req.target_uid);
    let reply_game = ServerId::new(req.reply_game_id);
    let world = env.login.locator.world_of(host);
    let (Some(world), Some(reply_game), ApplyKind::WORLD) = (world, reply_game, req.kind) else {
        return refused(Reason::PLAYER_CANNOT_ENTER_MP, String::new());
    };

    let judged = world
        .run(move |cx| judge_apply(cx.world, req, reply_game))
        .await;

    judged.unwrap_or_else(|error| {
        debug!("apply to {host} not judged: {error}");
        refused(Reason::PLAYER_CANNOT_ENTER_MP, String::new())
    })
}

fn judge_apply(world: &mut World, req: MpApplyReq, reply_game: ServerId) -> MpApplyRsp {
    let (host, applicant) = (Uid(req.target_uid), Uid(req.applicant_uid));
    let now = world.resource::<WallClock>().now();
    let player = world.resource::<PlayerIndex>().get(host);
    let name = player
        .map(|player| nickname(world, player))
        .unwrap_or_default();
    let answered = |outcome| MpApplyRsp {
        retcode: Retcode::SUCC.0,
        outcome,
        target_nickname: name.clone(),
        ..MpApplyRsp::default()
    };

    let times = times(world);
    let notify = req.notify.as_ref().and_then(payload);
    let card = sent_card(notify.as_ref()).cloned().unwrap_or_default();

    match host_judges(world, host, applicant, &card, now) {
        Judgement::Refuse(reason) => refused(reason, name),
        Judgement::Accept => {
            let until = now.saturating_add(times.enter_ttl);
            world
                .get_resource_or_init::<AllowedGuests>()
                .allow(applicant, until);

            answered(ApplyOutcome::ACCEPTED)
        }
        Judgement::AskHost => {
            let Some(notify) = notify else {
                return refused(Reason::SYSTEM_JUDGE, name);
            };

            let pending = PendingApply {
                kind: req.kind,
                reply_game,
                until: now.saturating_add(times.apply_ttl),
            };

            world
                .get_resource_or_init::<ApplyBook>()
                .0
                .insert(applicant, pending);

            let root = world.resource::<WorldState>().root;
            after(
                world,
                root,
                times.apply_ttl,
                u64::from(applicant.0),
                pending_expired,
            );
            send_packet(world, host, notify);

            answered(ApplyOutcome::QUEUED)
        }
    }
}

/// The applicant's `PlayerCard` with its own blacklist, which the host's world judges.
fn applicant_card(world: &World, player: Entity) -> Option<OnlinePlayerInfo> {
    let card = world.get::<PlayerCard>(player)?;

    Some(OnlinePlayerInfo {
        blacklist_uid_list: blacklist(world, player),
        ..card.0.clone()
    })
}

/// The applicant's card, read off the forwarded notify.
fn sent_card(notify: Option<&Packet>) -> Option<&OnlinePlayerInfo> {
    let Some(Packet::PlayerApplyEnterMpNotify(notify)) = notify else {
        return None;
    };
    notify.src_player_info.as_ref()
}

/// On the guest's game: a result from the host's game, or one this game decided for it.
pub(crate) async fn deliver(env: &RuntimeEnv, result: MpApplyResultNotify) {
    let guest = Uid(result.applicant_uid);

    #[cfg(all(feature = "world-home", feature = "feature-home"))]
    if result.kind == ApplyKind::HOME {
        return super::home::apply::deliver(env, result).await;
    }

    if result.kind != ApplyKind::WORLD {
        debug!("home apply result for {guest} dropped: this game hosts no homes");
        return;
    }

    let Some(world) = env.login.locator.world_of(guest) else {
        debug!("apply result for {guest}, who is gone, dropped");
        return;
    };

    if let Err(error) = world.run(move |cx| apply_result(cx, result)).await {
        debug!("apply result for {guest} not delivered: {error}");
    }
}

/// Ends the guest's apply and notifies the result, refusing it if the guest can no longer enter.
fn apply_result(cx: &mut WorldCx<'_>, result: MpApplyResultNotify) {
    let (guest, host) = (Uid(result.applicant_uid), Uid(result.target_uid));
    let Some(player) = cx.world.resource::<PlayerIndex>().get(guest) else {
        return;
    };

    cx.world.entity_mut(player).remove::<Applying>();

    let mut notify = PlayerApplyEnterMpResultNotify {
        target_uid: host.0,
        target_nickname: result.target_nickname,
        is_agreed: result.agreed,
        reason: Reason(i32::try_from(result.reason).unwrap_or_default()),
        ..PlayerApplyEnterMpResultNotify::default()
    };

    if cannot_enter_mp(cx.world, player) {
        debug!("{guest} cannot enter co-op, result from {host} refused");
        notify.is_agreed = false;
        notify.reason = Reason::PLAYER_CANNOT_ENTER_MP;
    }

    // The guest's `JoinPlayerSceneReq` starts the move.
    send(cx.world, Recipient::Player(guest), notify);
}

/// Only a transfer, mp availability and co-op refuse, and a guest in a domain keeps its yes.
fn cannot_enter_mp(world: &World, player: Entity) -> bool {
    is_entering(world, player) || mp_mode_available(world, player).is_err() || in_mp_mode(world)
}

async fn apply_to_host(env: &RuntimeEnv, guest: Uid, host: Uid, notify: GamePayload) {
    if let Some(result) = ask_host(env, guest, host, notify).await {
        deliver(env, result).await;
    }
}

/// `None` while the host decides, with the answer arriving later on `mp.apply_result`.
async fn ask_host(
    env: &RuntimeEnv,
    guest: Uid,
    host: Uid,
    notify: GamePayload,
) -> Option<MpApplyResultNotify> {
    let refusal = |reason: Reason, nickname: String| MpApplyResultNotify {
        kind: ApplyKind::WORLD,
        applicant_uid: guest.0,
        target_uid: host.0,
        reason: reason_code(reason),
        target_nickname: nickname,
        ..MpApplyResultNotify::default()
    };

    let context = Context::for_player(guest);
    let Some(game) = locate(env, host, &context).await else {
        return Some(refusal(Reason::PLAYER_CANNOT_ENTER_MP, String::new()));
    };

    let req = MpApplyReq {
        kind: ApplyKind::WORLD,
        applicant_uid: guest.0,
        target_uid: host.0,
        reply_game_id: env.broker.identity().id.get(),
        notify: Some(notify),
        ..MpApplyReq::default()
    };

    let route = env.broker.route_to(&game::MP_APPLY, game);
    let asked = env
        .broker
        .request_with_timeout(&route, &req, &context, APPLY_TIMEOUT)
        .await;
    let rsp = match asked {
        Ok(rsp) => rsp,
        Err(error) => {
            warn!("apply of {guest} to {host} on game {game:?} failed: {error}");
            return Some(refusal(Reason::SYSTEM_JUDGE, String::new()));
        }
    };

    match rsp.outcome {
        ApplyOutcome::QUEUED => None,
        ApplyOutcome::ACCEPTED => Some(MpApplyResultNotify {
            agreed: true,
            reason: reason_code(Reason::PLAYER_JUDGE),
            ..refusal(Reason::PLAYER_JUDGE, rsp.target_nickname)
        }),
        _ => Some(MpApplyResultNotify {
            reason: rsp.reason,
            ..refusal(Reason::PLAYER_JUDGE, rsp.target_nickname)
        }),
    }
}

/// The game holding `uid` online.
///
/// A login node granted but no game committed is absent.
pub(super) async fn locate(env: &RuntimeEnv, uid: Uid, context: &Context) -> Option<ServerId> {
    let req = LocatePlayersReq { uids: vec![uid.0], ..LocatePlayersReq::default() };
    let route = env.broker.route(&node::PLAYER_LOCATE);
    let rsp = match env.broker.request(&route, &req, context).await {
        Ok(rsp) => rsp,
        Err(error) => {
            warn!("locating {uid} failed: {error}");
            return None;
        }
    };

    let located = rsp.players.into_iter().find(|player| player.uid == uid.0)?;
    if located.presence != PlayerPresence::ONLINE {
        return None;
    }

    ServerId::new(located.game_id)
}

fn refused(reason: Reason, target_nickname: String) -> MpApplyRsp {
    MpApplyRsp {
        retcode: Retcode::SUCC.0,
        outcome: ApplyOutcome::REFUSED,
        reason: reason_code(reason),
        target_nickname,
        ..MpApplyRsp::default()
    }
}

/// Published after the flush, so the host's own response goes out first.
pub(super) fn publish_later(world: &mut World, game: ServerId, result: MpApplyResultNotify) {
    defer(world, move |cx| {
        let broker = cx.env().broker.clone();
        cx.env().login.spawn(async move {
            let route = broker.topic_to(&game::MP_APPLY_RESULT, game);
            let context = Context::for_player(Uid(result.applicant_uid));
            if let Err(error) = broker.publish(&route, &result, &context).await {
                warn!(
                    "apply result for {} not published: {error}",
                    result.applicant_uid
                );
            }
        });
    });
}

fn payload(notify: &GamePayload) -> Option<Packet> {
    notify
        .to_packet()
        .inspect_err(|error| warn!("apply notify dropped: {error}"))
        .ok()
}

fn send_packet(world: &mut World, uid: Uid, packet: Packet) {
    world
        .resource_mut::<Outbox>()
        .send_packet(Recipient::Player(uid), packet);
}

pub(super) fn after(
    world: &mut World,
    owner: Entity,
    delay: Duration,
    payload: u64,
    callback: fn(&mut World, Fired),
) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner,
        callback,
        payload,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("co-op timer not scheduled: {error}");
    }
}

pub(super) fn times(world: &World) -> CoopTimes {
    world
        .get_resource::<CoopTimes>()
        .copied()
        .unwrap_or_default()
}

pub(super) fn nickname(world: &World, player: Entity) -> String {
    world
        .get::<PlayerCard>(player)
        .map(|card| card.0.nickname.clone())
        .unwrap_or_default()
}

fn reason_code(reason: Reason) -> u32 {
    u32::try_from(reason.0).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::MpSettingType;
    use open_shen_proto::game::{PlayerLoginReq, PlayerLoginRsp};
    use open_shen_transport::proto::{
        SavePlayerRsp, SaveResult, TunnelSessionOpen, transfer_target,
    };
    use open_shen_transport::tunnel::{CloseReason, OutboundBatch, TunnelEvent};
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::enter::{LeavingWorld, ScenePresence, TransferReason};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::{WorldMode, set_mode};

    use super::*;
    use crate::coop::judge::MpBlock;
    use crate::coop::testing::{self, Coop, GUEST, HOST, NOW, THERE};
    use crate::runtime::testing::Sent;

    fn apply_to(host: Uid) -> Packet {
        PlayerApplyEnterMpReq {
            target_uid: host.0,
            ..PlayerApplyEnterMpReq::default()
        }
        .into()
    }

    async fn applied(coop: &mut Coop) -> i32 {
        let last = MessageKind::PlayerApplyEnterMpRsp;
        let Packet::PlayerApplyEnterMpRsp(rsp) = coop.request(8, apply_to(HOST), last).await else {
            unreachable!("request stops at the response");
        };

        assert_eq!(rsp.target_uid, HOST.0);

        rsp.retcode
    }

    async fn result(coop: &mut Coop) -> PlayerApplyEnterMpResultNotify {
        let kind = MessageKind::PlayerApplyEnterMpResultNotify;
        let Packet::PlayerApplyEnterMpResultNotify(notify) = coop.next(8, kind).await else {
            unreachable!("next stops at the kind");
        };
        *notify
    }

    async fn answer(coop: &mut Coop, is_agreed: bool) -> i32 {
        let req = PlayerApplyEnterMpResultReq {
            apply_uid: GUEST.0,
            is_agreed,
            ..PlayerApplyEnterMpResultReq::default()
        };

        let last = MessageKind::PlayerApplyEnterMpResultRsp;
        let Packet::PlayerApplyEnterMpResultRsp(rsp) = coop.request(7, req.into(), last).await
        else {
            unreachable!("request stops at the response");
        };

        assert_eq!((rsp.apply_uid, rsp.is_agreed), (GUEST.0, is_agreed));

        rsp.retcode
    }

    /// The host's apply outlasting the applying window, which the 7.2 prompt's 10 s does not.
    async fn outlast_the_window(coop: &Coop) {
        let times = CoopTimes {
            apply_ttl: Duration::from_secs(20),
            ..CoopTimes::default()
        };
        coop.on(HOST, move |world| world.insert_resource(times))
            .await;
    }

    /// The agreed result reaches the guest, which asks to join as the 7.2 client does.
    async fn joins(coop: &mut Coop) {
        assert!(result(coop).await.is_agreed);
        assert_eq!(
            coop.join_scene(8, HOST).await,
            WireRetcode::JOIN_OTHER_WAIT.0
        );
    }

    async fn asked(coop: &mut Coop) -> PlayerApplyEnterMpNotify {
        let kind = MessageKind::PlayerApplyEnterMpNotify;
        let Packet::PlayerApplyEnterMpNotify(notify) = coop.next(7, kind).await else {
            unreachable!("next stops at the kind");
        };
        *notify
    }

    fn to_host() -> transfer_target::Target {
        transfer_target::Target::PlayerUid(HOST.0)
    }

    const APPLICANT: Uid = Uid(40001);

    /// The host in its world with `APPLICANT`'s apply pending.
    fn booked() -> (
        std::sync::Arc<open_shen_ecs::prelude::Registry>,
        World,
        Entity,
    ) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let pending = PendingApply {
            kind: ApplyKind::WORLD,
            reply_game: ServerId::new(1).unwrap(),
            until: UnixMillis(NOW.0 + 20_000),
        };

        let mut book = world.get_resource_or_init::<ApplyBook>();
        book.0.insert(APPLICANT, pending);

        (registry, world, host)
    }

    fn answered_by(world: &mut World, uid: Uid, is_agreed: bool) -> Retcode {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        let ctx = HandlerCtx {
            uid,
            player,
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let req = PlayerApplyEnterMpResultReq {
            apply_uid: APPLICANT.0,
            is_agreed,
            ..PlayerApplyEnterMpResultReq::default()
        };

        Retcode(on_apply_result(world, &ctx, req).retcode)
    }

    const BLOCK_END: u32 = (NOW.0 / 1000) as u32 + 60;

    #[test]
    fn a_blocked_applicant_is_answered_with_its_block_end() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, GUEST);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        world.entity_mut(guest).insert(MpBlock(BLOCK_END));
        let ctx = HandlerCtx {
            uid: GUEST,
            player: guest,
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let req = PlayerApplyEnterMpReq {
            target_uid: HOST.0,
            ..PlayerApplyEnterMpReq::default()
        };

        let rsp = on_apply(&mut world, &ctx, req);

        assert_eq!(Retcode(rsp.retcode), Retcode::MP_IS_BLOCK);
        assert_eq!(rsp.param, BLOCK_END);
        assert!(world.get::<Applying>(guest).is_none());
    }

    #[test]
    fn a_blocked_host_answering_an_apply_is_refused_and_the_apply_stays_pending() {
        let (_, mut world, host) = booked();
        world.entity_mut(host).insert(MpBlock(BLOCK_END));
        let ctx = HandlerCtx {
            uid: HOST,
            player: host,
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };

        for is_agreed in [true, false] {
            let req = PlayerApplyEnterMpResultReq {
                apply_uid: APPLICANT.0,
                is_agreed,
                ..PlayerApplyEnterMpResultReq::default()
            };

            let rsp = on_apply_result(&mut world, &ctx, req);

            assert_eq!(Retcode(rsp.retcode), Retcode::MP_IS_BLOCK);
            assert_eq!((rsp.param, rsp.apply_uid), (BLOCK_END, APPLICANT.0));
        }

        assert!(still_pending(&world));
        assert_eq!(allowed(&world), 0);
    }

    fn still_pending(world: &World) -> bool {
        world.resource::<ApplyBook>().0.contains_key(&APPLICANT)
    }

    fn allowed(world: &World) -> usize {
        let allowed = world.get_resource::<AllowedGuests>();
        allowed.map_or(0, |allowed| allowed.reserved(NOW))
    }

    #[test]
    fn an_applicant_whose_card_blocks_the_host_is_refused_without_asking() {
        let (_, mut world, _) = booked();
        world.resource_mut::<ApplyBook>().0.clear();
        testing::set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);
        let blocker = |blacklist: Vec<u32>| MpApplyReq {
            kind: ApplyKind::WORLD,
            applicant_uid: APPLICANT.0,
            target_uid: HOST.0,
            notify: Some(GamePayload::from_packet(
                &PlayerApplyEnterMpNotify {
                    src_player_info: Some(OnlinePlayerInfo {
                        uid: APPLICANT.0,
                        blacklist_uid_list: blacklist,
                        ..OnlinePlayerInfo::default()
                    }),
                    ..PlayerApplyEnterMpNotify::default()
                }
                .into(),
            )),
            ..MpApplyReq::default()
        };

        let reply_game = ServerId::new(1).unwrap();
        let outbox = |world: &World| world.resource::<open_shen_ecs::prelude::Outbox>().len();
        let before = outbox(&world);

        let judged = judge_apply(&mut world, blocker(vec![HOST.0]), reply_game);
        assert_eq!(judged.outcome, ApplyOutcome::REFUSED);
        assert_eq!(judged.reason, reason_code(Reason::PLAYER_IN_BLACKLIST));
        assert!(!still_pending(&world));
        assert_eq!(outbox(&world), before);

        testing::set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        let judged = judge_apply(&mut world, blocker(vec![HOST.0]), reply_game);
        assert_eq!(judged.outcome, ApplyOutcome::REFUSED);
        assert_eq!(allowed(&world), 0);

        let judged = judge_apply(&mut world, blocker(vec![30001]), reply_game);
        assert_eq!(judged.outcome, ApplyOutcome::ACCEPTED);
    }

    #[test]
    fn a_pending_apply_expires_after_its_host_left() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);
        let notify = PlayerApplyEnterMpNotify::default().into();
        let req = MpApplyReq {
            kind: ApplyKind::WORLD,
            applicant_uid: APPLICANT.0,
            target_uid: HOST.0,
            notify: Some(GamePayload::from_packet(&notify)),
            ..MpApplyReq::default()
        };

        let judged = judge_apply(&mut world, req, ServerId::new(1).unwrap());
        assert_eq!(judged.outcome, ApplyOutcome::QUEUED);
        registry.extract_player(&mut world, HOST).unwrap();
        if world.get_entity(host).is_ok() {
            world.despawn(host);
        }

        world.insert_resource(WallClock::new(UnixMillis(NOW.0 + 20_000)));
        open_shen_ecs::prelude::fire_due(&mut world, &mut |_| {});
        assert!(!still_pending(&world));
    }

    #[test]
    fn a_guests_answer_to_the_hosts_apply_is_refused() {
        let (registry, mut world, _) = booked();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let refused = Retcode::MP_PLAYER_NOT_ENTERABLE;
        assert_eq!(answered_by(&mut world, GUEST, true), refused);
        assert_eq!(answered_by(&mut world, GUEST, false), refused);
        assert!(still_pending(&world));
        assert_eq!(allowed(&world), 0);
        assert_eq!(answered_by(&mut world, HOST, true), Retcode::SUCC);
        assert_eq!(allowed(&world), 1);
    }

    #[test]
    fn a_host_leaving_or_alone_in_a_dungeon_cannot_agree() {
        let (_, mut world, host) = booked();
        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::Dungeon;
        let in_dungeon = answered_by(&mut world, HOST, true);
        assert_eq!(in_dungeon, Retcode::MP_PLAYER_NOT_ENTERABLE);
        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::BigWorld;
        world.entity_mut(host).insert(LeavingWorld);
        let leaving = answered_by(&mut world, HOST, true);
        assert_eq!(leaving, Retcode::MP_PLAYER_NOT_ENTERABLE);
        assert!(still_pending(&world));
        assert_eq!(allowed(&world), 0);
        assert_eq!(answered_by(&mut world, HOST, false), Retcode::SUCC);
        assert!(!still_pending(&world));
    }

    #[test]
    fn a_host_on_its_way_into_a_dungeon_can_still_agree() {
        let (_, mut world, host) = booked();
        testing::bound_for_dungeon(&mut world, host);
        assert_eq!(answered_by(&mut world, HOST, true), Retcode::SUCC);
        assert_eq!(allowed(&world), 1);

        let (_, mut world, host) = booked();
        testing::bound_for_dungeon(&mut world, host);
        testing::ready(&mut world, host);
        assert_eq!(answered_by(&mut world, HOST, true), Retcode::SUCC);
        assert_eq!(allowed(&world), 1);
    }

    #[test]
    fn a_host_whose_mp_mode_is_unavailable_answers_without_judging() {
        let (_, mut world, host) = booked();
        testing::into_dungeon(&mut world, host, DungeonKind::Plot);
        assert_eq!(answered_by(&mut world, HOST, true), Retcode::SUCC);
        assert_eq!(answered_by(&mut world, HOST, false), Retcode::SUCC);
        assert!(still_pending(&world));
        assert_eq!(allowed(&world), 0);
    }

    #[test]
    fn a_host_in_a_closed_scene_can_still_decline() {
        let (_, mut world, host) = booked();
        testing::into_firmament(&mut world, host);

        assert_eq!(answered_by(&mut world, HOST, false), Retcode::SUCC);
        assert!(!still_pending(&world));
        assert_eq!(allowed(&world), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn agreeing_in_a_closed_scene_tells_both_players_why_nobody_joins() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);
        asked(&mut coop).await;
        coop.on(HOST, |world| {
            let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
            testing::into_firmament(world, host);
        })
        .await;

        let locked = Retcode::MP_SCENE_MP_IS_LOCKED_FIRMAMENT;
        assert_eq!(answer(&mut coop, true).await, locked.0);

        let told = result(&mut coop).await;
        assert!(!told.is_agreed);
        assert_eq!(told.reason, Reason::SCENE_CANNOT_ENTER);
        assert_eq!(coop.on(HOST, |world| allowed(world)).await, 0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_enter_freely_host_in_a_closed_scene_refuses_before_the_guest_leaves() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        coop.on(HOST, |world| {
            let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
            testing::into_firmament(world, host);
        })
        .await;

        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);

        let told = result(&mut coop).await;
        assert!(!told.is_agreed);
        assert_eq!(told.reason, Reason::SCENE_CANNOT_ENTER);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_apply_reaches_the_host_as_an_apply_notify() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);
        let notify = asked(&mut coop).await;
        assert_eq!(notify.src_player_info.unwrap().uid, GUEST.0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_no_enter_host_is_asked_like_an_after_apply_one() {
        let mut coop = Coop::pair(MpSettingType::NO_ENTER).await;
        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);
        let notify = asked(&mut coop).await;
        assert_eq!(notify.src_player_info.unwrap().uid, GUEST.0);
        coop.shutdown().await;
    }

    /// Fills `GUEST`'s blacklist on its own world.
    #[cfg(feature = "feature-social")]
    async fn guest_blocks(coop: &Coop, uids: &'static [u32]) {
        coop.on(GUEST, move |world| {
            let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
            testing::block(world, guest, uids);
        })
        .await;
    }

    #[cfg(feature = "feature-social")]
    #[tokio::test(start_paused = true)]
    async fn an_apply_forwards_the_applicants_blacklist_on_its_card() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        guest_blocks(&coop, &[50002, 50001]).await;

        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);

        let card = asked(&mut coop).await.src_player_info.unwrap();
        assert_eq!(card.uid, GUEST.0);
        assert_eq!(card.blacklist_uid_list, [50001, 50002]);
        coop.shutdown().await;
    }

    #[cfg(feature = "feature-social")]
    #[tokio::test(start_paused = true)]
    async fn an_agreed_result_admits_a_guest_who_blocked_the_host_after_applying() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        guest_blocks(&coop, &[HOST.0]).await;

        assert_eq!(answer(&mut coop, true).await, Retcode::SUCC.0);

        joins(&mut coop).await;
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_repeat_apply_after_the_window_asks_the_host_again() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        coop.pass(12).await;
        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);
        asked(&mut coop).await;
        coop.pass(5).await;
        assert_eq!(answer(&mut coop, true).await, Retcode::SUCC.0);
        assert!(result(&mut coop).await.is_agreed);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_applying_window_blocks_a_second_apply_for_ten_seconds() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        assert_eq!(applied(&mut coop).await, Retcode::MP_OTHER_ENTERING.0);
        coop.pass(10).await;
        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_unanswered_apply_expires_with_system_judge() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        coop.pass(20).await;
        let notify = result(&mut coop).await;
        assert!(!notify.is_agreed);
        assert_eq!(notify.reason, Reason::SYSTEM_JUDGE);
        assert_eq!(answer(&mut coop, true).await, Retcode::FAIL.0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_decline_as_the_clients_ten_second_prompt_runs_out_is_answered() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        coop.pass(10).await;
        assert_eq!(answer(&mut coop, false).await, Retcode::SUCC.0);
        let notify = result(&mut coop).await;
        assert_eq!(notify.reason, Reason::PLAYER_JUDGE);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_declined_apply_reaches_the_guest_who_stays() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        assert_eq!(answer(&mut coop, false).await, Retcode::SUCC.0);
        let notify = result(&mut coop).await;
        assert_eq!((notify.is_agreed, notify.target_uid), (false, HOST.0));
        assert_eq!(notify.reason, Reason::PLAYER_JUDGE);
        assert_eq!(notify.target_nickname, format!("Player{}", HOST.0));
        assert_eq!(
            coop.harness.world(GUEST.0).key(),
            crate::coop::admit::big(GUEST)
        );
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_agreed_guests_join_request_is_answered_then_moves_it() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        assert_eq!(answer(&mut coop, true).await, Retcode::SUCC.0);
        let notify = result(&mut coop).await;
        assert!(notify.is_agreed);
        coop.pass(1).await;
        let stayed = coop.harness.world(GUEST.0).key();
        assert_eq!(stayed, crate::coop::admit::big(GUEST));

        let retcode = coop.join_scene(8, HOST).await;

        assert_eq!(retcode, WireRetcode::JOIN_OTHER_WAIT.0);
        let (target, _, _) = coop.transferred(8, GUEST).await;
        assert_eq!(target.target, Some(to_host()));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_join_naming_the_player_itself_fails_and_leaves_it_in_place() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;

        let retcode = coop.join_scene(8, GUEST).await;

        assert_eq!(retcode, Retcode::FAIL.0);
        coop.pass(1).await;
        let stayed = coop.on(GUEST, |world| {
            world.resource::<PlayerIndex>().get(GUEST).is_some()
        });

        assert!(stayed.await);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_avatar_joining_itself_is_refused_as_dead_first() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        let killed = coop.on(GUEST, |world| {
            let player = world.resource::<PlayerIndex>().get(GUEST).unwrap();
            let avatar = current_avatar(world, player).unwrap();
            let dead = Life { state: LifeState::Dead, ..Life::ALIVE };
            world.entity_mut(avatar).insert(dead);
        });

        killed.await;

        let retcode = coop.join_scene(8, GUEST).await;

        assert_eq!(retcode, WireRetcode::AVATAR_NOT_ALIVE.0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_enter_freely_host_is_joined_without_being_asked() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        assert!(result(&mut coop).await.is_agreed);
        assert_eq!(
            coop.join_scene(8, HOST).await,
            WireRetcode::JOIN_OTHER_WAIT.0
        );
        let (target, _, _) = coop.transferred(8, GUEST).await;
        assert_eq!(target.target, Some(to_host()));
        assert!(coop.none(7, MessageKind::PlayerApplyEnterMpNotify).await);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_result_after_the_applying_window_still_reaches_the_guest() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        outlast_the_window(&coop).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        coop.pass(15).await;
        assert_eq!(answer(&mut coop, true).await, Retcode::SUCC.0);
        assert!(result(&mut coop).await.is_agreed);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_pending_host_is_refused_like_an_absent_one() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        coop.pending.lock().unwrap().insert(HOST.0);
        applied(&mut coop).await;
        let notify = result(&mut coop).await;
        assert!(!notify.is_agreed);
        assert_eq!(notify.reason, Reason::PLAYER_CANNOT_ENTER_MP);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_agreed_result_for_an_ineligible_guest_becomes_a_refusal() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        coop.on(GUEST, |world| {
            let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
            world.entity_mut(guest).insert(LeavingWorld);
        })
        .await;
        assert_eq!(answer(&mut coop, true).await, Retcode::SUCC.0);
        let notify = result(&mut coop).await;
        assert!(!notify.is_agreed);
        assert_eq!(notify.reason, Reason::PLAYER_CANNOT_ENTER_MP);
        assert_eq!(
            coop.harness.world(GUEST.0).key(),
            crate::coop::admit::big(GUEST)
        );
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_declined_result_for_a_guest_already_in_co_op_says_it_cannot_enter_mp() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        applied(&mut coop).await;
        asked(&mut coop).await;
        coop.on(GUEST, |world| set_mode(world, WorldMode::Multi))
            .await;

        assert_eq!(answer(&mut coop, false).await, Retcode::SUCC.0);

        let notify = result(&mut coop).await;
        assert!(!notify.is_agreed);
        assert_eq!(notify.reason, Reason::PLAYER_CANNOT_ENTER_MP);
        coop.shutdown().await;
    }

    #[test]
    fn only_a_transfer_unavailable_mp_mode_or_co_op_stops_an_applicants_result() {
        let registry = testing::registry();
        let applicant = |kind: SceneKind| {
            let mut world = testing::world(&registry, GUEST);
            let guest = testing::player(&mut world, &registry, GUEST, kind);

            (world, guest)
        };

        let (mut world, guest) = applicant(SceneKind::BigWorld);
        assert!(!cannot_enter_mp(&world, guest));
        testing::close_co_op(&mut world);
        world
            .entity_mut(guest)
            .insert(Applying { host: HOST, since: NOW });
        assert!(!cannot_enter_mp(&world, guest));
        testing::into_dungeon(&mut world, guest, DungeonKind::Fight);
        assert!(!cannot_enter_mp(&world, guest));
        testing::into_dungeon(&mut world, guest, DungeonKind::Plot);
        assert!(cannot_enter_mp(&world, guest));

        let (mut world, guest) = applicant(SceneKind::BigWorld);
        world.entity_mut(guest).insert(LeavingWorld);
        assert!(cannot_enter_mp(&world, guest));

        let (mut world, guest) = applicant(SceneKind::BigWorld);
        testing::bound_for_dungeon(&mut world, guest);
        assert!(cannot_enter_mp(&world, guest));

        let (mut world, guest) = applicant(SceneKind::BigWorld);
        set_mode(&mut world, WorldMode::Multi);
        assert!(cannot_enter_mp(&world, guest));

        let (mut world, guest) = applicant(SceneKind::BigWorld);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        assert!(cannot_enter_mp(&world, guest));
    }

    fn probed(world: &mut World, player: Entity) -> (Retcode, Vec<u32>) {
        let ctx = HandlerCtx {
            uid: HOST,
            player,
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let rsp = on_availability(world, &ctx, GetPlayerMpModeAvailabilityReq::default());

        (Retcode(rsp.mp_ret), rsp.param_list)
    }

    #[test]
    fn the_availability_probe_answers_the_refusal_with_its_params() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::into_dungeon(&mut world, host, DungeonKind::Plot);
        let refusal = (Retcode::MP_ENTER_MAIN_PLAYER_IN_PLOT, vec![1]);
        assert_eq!(probed(&mut world, host), refusal);
    }

    #[test]
    fn the_availability_probe_ignores_the_applicant_checks() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert_eq!(probed(&mut world, host), (Retcode::SUCC, Vec::new()));

        testing::into_dungeon(&mut world, host, DungeonKind::Fight);
        assert_eq!(probed(&mut world, host), (Retcode::SUCC, Vec::new()));
    }

    #[tokio::test(start_paused = true)]
    async fn the_availability_probe_is_answered_over_the_wire() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        let probe = GetPlayerMpModeAvailabilityReq::default().into();
        let last = MessageKind::GetPlayerMpModeAvailabilityRsp;
        let Packet::GetPlayerMpModeAvailabilityRsp(rsp) = coop.request(8, probe, last).await else {
            unreachable!("request stops at the response");
        };

        assert_eq!((rsp.retcode, rsp.mp_ret), (0, 0));
        coop.shutdown().await;
    }

    fn login_rsp(packets: &[Packet]) -> &PlayerLoginRsp {
        packets
            .iter()
            .find_map(|packet| match packet {
                Packet::PlayerLoginRsp(rsp) => Some(rsp.as_ref()),
                _ => None,
            })
            .expect("a login response")
    }

    fn enter_reason(packets: &[Packet]) -> u32 {
        packets
            .iter()
            .find_map(|packet| match packet {
                Packet::PlayerEnterSceneNotify(notify) => Some(notify.enter_reason),
                _ => None,
            })
            .expect("an entry")
    }

    #[tokio::test(start_paused = true)]
    async fn a_guest_moves_within_one_server_through_the_same_steps() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        joins(&mut coop).await;
        let (target, blob, version) = coop.transferred(8, GUEST).await;
        let packets = coop.arrive(9, GUEST, target, (blob, version)).await;
        let rsp = login_rsp(&packets);
        assert!(rsp.is_transfer);
        assert_eq!((rsp.retcode, rsp.target_uid), (Retcode::SUCC.0, HOST.0));
        assert_eq!(enter_reason(&packets), TransferReason::TeamJoin.code());
        assert!(
            !packets
                .iter()
                .any(|packet| matches!(packet, Packet::JoinPlayerFailNotify(_)))
        );
        coop.placed(9, &packets).await;
        let jumped = coop.on(HOST, |world| testing::host_entering(world)).await;
        assert_eq!(jumped, Some(TransferReason::HostFromSingleToMp));
        assert_eq!(
            coop.harness.world(GUEST.0).key(),
            crate::coop::admit::big(HOST)
        );
        coop.shutdown().await;
    }

    async fn host_world_state(coop: &Coop) -> (WorldMode, bool, usize) {
        coop.on(HOST, |world| {
            let now = world.resource::<WallClock>().now();
            let allowed = world.get_resource::<AllowedGuests>();
            let arriving = allowed.map_or(0, |allowed| allowed.arriving(now));
            let present = world.resource::<PlayerIndex>().get(GUEST).is_some();
            (world.resource::<WorldState>().mode, present, arriving)
        })
        .await
    }

    #[tokio::test(start_paused = true)]
    async fn a_guest_whose_session_closes_before_attach_is_held_and_never_turns_the_world_multi() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        joins(&mut coop).await;
        let (target, blob, version) = coop.transferred(8, GUEST).await;
        let open = TunnelSessionOpen {
            uid: GUEST.0,
            account_id: GUEST.0,
            login_epoch: 9,
            transfer: Some(target),
            ..TunnelSessionOpen::default()
        };

        coop.gate(9).open_with(9, &open, None);
        let login = PlayerLoginReq { client_token: 9, ..PlayerLoginReq::default() };
        coop.gate(9).send_packet(9, login.into(), 0);
        coop.harness.node.commit().await;
        let mut close = OutboundBatch::default();
        close.session_close(coop.harness.gate.key(9).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(close).unwrap();
        coop.pass(1).await;
        coop.harness.answer_load(Some(blob), version).await;
        let saved = coop.harness.dbgate.next_save().await;
        assert_eq!(saved.message.uid, GUEST.0);
        let held = host_world_state(&coop).await;
        assert_eq!(held, (WorldMode::Single, true, 0));
        coop.pass(120).await;
        let left = host_world_state(&coop).await;
        assert_eq!(left, (WorldMode::Single, false, 0));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_guest_held_mid_arrival_logs_in_again_into_that_arrival() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        joins(&mut coop).await;
        let (target, blob, version) = coop.transferred(8, GUEST).await;
        coop.arrive(9, GUEST, target, (blob, version)).await;
        let mut close = OutboundBatch::default();
        close.session_close(coop.harness.gate.key(9).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(close).unwrap();
        coop.pass(1).await;
        let packets = coop.relogin(10, GUEST).await;
        let entered = testing::entered(&packets);
        assert_eq!(
            entered,
            Some((Retcode::SUCC.0, 3, TransferReason::TeamJoin.code()))
        );
        coop.placed(10, &packets).await;
        assert_eq!(host_world_state(&coop).await, (WorldMode::Multi, true, 0));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_guest_held_before_its_first_entry_logs_in_again_at_the_host() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        joins(&mut coop).await;
        let (target, blob, version) = coop.transferred(8, GUEST).await;
        let open = TunnelSessionOpen {
            uid: GUEST.0,
            account_id: GUEST.0,
            login_epoch: 9,
            transfer: Some(target),
            ..TunnelSessionOpen::default()
        };

        coop.gate(9).open_with(9, &open, None);
        let login = PlayerLoginReq { client_token: 9, ..PlayerLoginReq::default() };
        coop.gate(9).send_packet(9, login.into(), 0);
        coop.harness.node.commit().await;
        let mut close = OutboundBatch::default();
        close.session_close(coop.harness.gate.key(9).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(close).unwrap();
        coop.pass(1).await;
        coop.harness.answer_load(Some(blob), version).await;
        coop.harness.dbgate.next_save().await;
        let packets = coop.relogin(10, GUEST).await;
        let entered = testing::entered(&packets);
        assert_eq!(
            entered,
            Some((Retcode::SUCC.0, 3, TransferReason::TeamJoin.code()))
        );
        coop.placed(10, &packets).await;
        assert_eq!(host_world_state(&coop).await, (WorldMode::Multi, true, 0));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_transfer_waits_for_the_save_acknowledgement() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        joins(&mut coop).await;
        let harness = &mut coop.harness;
        let mut held = Vec::new();
        loop {
            tokio::select! {
                request = harness.dbgate.next_save() => held.push(request),
                event = harness.gate.next() => if let TunnelEvent::Transfer { .. } = event {
                    panic!("a transfer before its save was acknowledged");
                },
                () = tokio::time::sleep(Duration::from_secs(1)) => break,
            }
        }

        assert!(!held.is_empty());
        for request in held {
            let reply = SavePlayerRsp {
                retcode: Retcode::SUCC.0,
                result: SaveResult::WRITTEN,
                stored_data_version: request.message.data_version,
                ..SavePlayerRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }

        let (target, _, _) = coop.transferred(8, GUEST).await;
        assert_eq!(target.target, Some(to_host()));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_host_sends_the_guest_home_with_join_player_fail() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        joins(&mut coop).await;
        let (_, blob, version) = coop.transferred(8, GUEST).await;
        let absent = crate::coop::Target::Player(Uid(99_999)).to_proto();
        let packets = coop.arrive(9, GUEST, absent, (blob, version)).await;
        let failed = packets.iter().find_map(|packet| match packet {
            Packet::JoinPlayerFailNotify(notify) => Some(notify.retcode),
            _ => None,
        });

        assert_eq!(failed, Some(Retcode::MP_OWNER_NOT_ENTER.0));
        assert_eq!(login_rsp(&packets).retcode, Retcode::SUCC.0);
        assert_eq!(
            coop.harness.world(GUEST.0).key(),
            crate::coop::admit::big(GUEST)
        );
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_unacknowledged_transfer_closes_with_transfer_failed() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        applied(&mut coop).await;
        joins(&mut coop).await;
        coop.pass(31).await;
        loop {
            match coop.harness.gate.next_sent().await {
                Sent::Closed(8, reason) => {
                    assert_eq!(reason, CloseReason::TransferFailed);
                    break;
                }
                Sent::Packet(..) | Sent::Closed(..) => {}
            }
        }

        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_guest_moves_across_servers_through_the_same_steps() {
        let mut coop = Coop::apart().await;
        coop.born(THERE + 7, HOST).await;
        coop.born(8, GUEST).await;
        coop.mp_setting(HOST, MpSettingType::ENTER_FREELY).await;
        assert_eq!(applied(&mut coop).await, Retcode::SUCC.0);
        joins(&mut coop).await;
        let (target, blob, version) = coop.transferred(8, GUEST).await;
        assert_eq!(target.target, Some(to_host()));
        let packets = coop.arrive(THERE + 8, GUEST, target, (blob, version)).await;
        let rsp = login_rsp(&packets);
        assert!(rsp.is_transfer);
        assert_eq!((rsp.retcode, rsp.target_uid), (Retcode::SUCC.0, HOST.0));
        assert_eq!(enter_reason(&packets), TransferReason::TeamJoin.code());
        let peer = &coop.peer.as_ref().unwrap().env;
        assert!(peer.login.locator.world_of(GUEST).is_some());
        assert!(coop.harness.env.login.locator.get(GUEST).is_none());
        coop.shutdown().await;
    }
}
