//! Match intents against multi's match service, its `match.result` pushes and routes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_ecs::prelude::{PlayerIndex, Registrar, Resource, World};
use open_shen_feature_match::match_state::MatchState;
use open_shen_feature_match::match_state::events::{MatchEvent, on_match_event};
use open_shen_feature_match::match_state::{
    MatchTarget, RemoveReason, on_member_joined, on_member_left, on_team_started,
};
use open_shen_feature_match::request::{
    CancelMatch, CoOpCheck, ConfirmMatch, MatchPlayer, MultiReply, ReportMatchMember, StartMatch,
    SyncMatchUnit, on_match_reply,
};
use open_shen_protobuf::Message;
use open_shen_transport::PartitionRpc;
use open_shen_transport::catalogue::multi;
use open_shen_transport::proto::{
    AddMatchUnitReq, AddMatchUnitRsp, ConfirmMatchReq, ConfirmMatchRsp, CreateGcgDuelRsp,
    GcgMatchDeck, MatchKindBin, MatchMemberNotify, MatchPlayerInfo, MatchRemoveReason,
    MatchResultNotify, RemoveMatchUnitReq, RemoveMatchUnitRsp, SyncMatchUnitReq, SyncMatchUnitRsp,
    match_result_notify::Event,
};
use open_shen_types::{Retcode, Uid, UnixMillis};
use open_shen_world_dungeon::CandidateTeamStarted;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tokio::sync::mpsc::UnboundedReceiver;
use tracing::{debug, warn};

use super::calls;
#[cfg(feature = "feature-gcg")]
use super::gcg::match_deck as card_game_deck;
use super::mp::{blacklist, own_scene_open};
use crate::coop::{PlayerJoinedWorld, PlayerLeftWorld, has_pre_entered};
use crate::runtime::RuntimeEnv;

static FAILURES: AtomicU32 = AtomicU32::new(0);

/// The match id of each host's last start here, for a cancel sent once its state is idle.
///
/// Dropped once the host is idle with nothing left to send, or by the cancel that reads it.
#[derive(Resource, Default)]
struct StartedPools(HashMap<Uid, u32>);

pub(crate) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(CoOpCheck { check: Some(own_scene_open) });
    });

    r.on_intent(start_match);
    r.on_intent(cancel_match);
    r.on_intent(confirm_match);
    r.on_intent(sync_unit);
    r.on_intent(report_member);
    r.on_event(member_joined);
    r.on_event(member_left);
    r.on_event(team_started);
}

fn member_joined(world: &mut World, event: &PlayerJoinedWorld) {
    on_member_joined(world, event.host, event.uid);
}

fn member_left(world: &mut World, event: &PlayerLeftWorld) {
    on_member_left(world, event.host, event.uid);
}

/// The inviter's match ends as interrupted.
fn team_started(world: &mut World, event: &CandidateTeamStarted) {
    on_team_started(world, event.host);
}

/// A card game start runs `check_can_match` first, and its seat rides as the unit's deck.
fn start_match(world: &mut World, intent: StartMatch) {
    let StartMatch { uid, target, mut players, params } = intent;
    if let Some(member) = matching_member(world, uid, &players) {
        debug!("{uid}'s match refused: {member} in the world is still matching");
        let refused = MultiReply::Failed(Retcode::MATCH_ALREADY_IN_MATCH);
        return on_match_reply(world, uid, refused);
    }

    let gcg = match target {
        MatchTarget::Gcg { match_id } => match card_game_deck(world, uid, match_id) {
            Ok(deck) => Some(deck),
            Err(retcode) => {
                debug!("{uid}'s card game match {match_id} refused: {retcode:?}");
                return on_match_reply(world, uid, MultiReply::Failed(retcode));
            }
        },
        _ => None,
    };

    fill_blacklists(world, &mut players);
    fill_hider_counts(world, &mut players);
    let request = add_request(target, wants_host(world, target), &players, &params, gcg);
    let mut started = world.get_resource_or_init::<StartedPools>();
    started.0.insert(uid, request.target_id);
    let pool = pool_of(world, uid);
    call(world, uid, pool, &multi::MATCH_UNIT_ADD, request, added);
}

/// A unit member other than `uid` whose own match is running: multi sees one partition only.
fn matching_member(world: &World, uid: Uid, players: &[MatchPlayer]) -> Option<Uid> {
    let index = world.resource::<PlayerIndex>();
    let matching = |member: &Uid| {
        let state = index
            .get(*member)
            .and_then(|player| world.get::<MatchState>(player));
        state.is_some_and(|state| !state.is_idle())
    };

    players
        .iter()
        .map(|player| player.uid)
        .filter(|&member| member != uid)
        .find(matching)
}

/// Without feature-gcg nothing can seat a card game player.
#[cfg(not(feature = "feature-gcg"))]
fn card_game_deck(_: &World, _: Uid, _: u32) -> Result<GcgMatchDeck, Retcode> {
    Err(Retcode::FAIL)
}

/// Whether the match identity is host: a multiplayer world or a guest on its way in.
fn wants_host(world: &World, target: MatchTarget) -> bool {
    let multiplayer = match target {
        MatchTarget::General { .. } => world.resource::<PlayerIndex>().len() > 1,
        MatchTarget::Dungeon(_) | MatchTarget::MpPlay(_) | MatchTarget::Gcg { .. } => world
            .get_resource::<WorldState>()
            .is_some_and(|state| state.mode == WorldMode::Multi),
    };

    multiplayer || has_pre_entered(world)
}

/// Fills the blacklist of every player held here.
fn fill_blacklists(world: &World, players: &mut [MatchPlayer]) {
    let index = world.resource::<PlayerIndex>();
    for player in players {
        if let Some(entity) = index.get(player.uid) {
            player.blacklist = blacklist(world, entity).into_iter().map(Uid).collect();
        }
    }
}

/// Fills the hide and seek count of every player held here.
#[cfg(feature = "feature-activity")]
fn fill_hider_counts(world: &World, players: &mut [MatchPlayer]) {
    use open_shen_feature_activity::activities::hide_and_seek::hider_count;

    let index = world.resource::<PlayerIndex>();
    for player in players {
        if let Some(entity) = index.get(player.uid) {
            player.hide_and_seek_hider_count = hider_count(world, entity);
        }
    }
}

#[cfg(not(feature = "feature-activity"))]
fn fill_hider_counts(_: &World, _: &mut [MatchPlayer]) {}

fn cancel_match(world: &mut World, CancelMatch { uid, reason }: CancelMatch) {
    let request = RemoveMatchUnitReq {
        uid: uid.0,
        reason: remove_reason(reason),
        ..RemoveMatchUnitReq::default()
    };
    let pool = take_pool(world, uid);
    call(
        world,
        uid,
        pool,
        &multi::MATCH_UNIT_REMOVE,
        request,
        removed,
    );
}

fn confirm_match(world: &mut World, ConfirmMatch { uid, reply }: ConfirmMatch) {
    let request = ConfirmMatchReq {
        uid: uid.0,
        agree: reply.is_agree(),
        ..ConfirmMatchReq::default()
    };
    let pool = pool_of(world, uid);
    call(
        world,
        uid,
        pool,
        &multi::MATCH_UNIT_CONFIRM,
        request,
        confirmed,
    );
}

fn sync_unit(world: &mut World, SyncMatchUnit { uid, players }: SyncMatchUnit) {
    let request = sync_request(world, uid, players);
    let pool = pool_of(world, uid);
    call(world, uid, pool, &multi::MATCH_UNIT_SYNC, request, synced);
}

/// Refills each player, since multi replaces the ones it holds.
fn sync_request(world: &World, uid: Uid, mut players: Vec<MatchPlayer>) -> SyncMatchUnitReq {
    fill_blacklists(world, &mut players);
    fill_hider_counts(world, &mut players);

    SyncMatchUnitReq {
        uid: uid.0,
        players: players.iter().map(player_info).collect(),
        ..SyncMatchUnitReq::default()
    }
}

fn report_member(world: &mut World, report: ReportMatchMember) {
    let ReportMatchMember { host, uid, joined } = report;
    let notify = MatchMemberNotify {
        host_uid: host.0,
        uid: uid.0,
        joined,
        ..MatchMemberNotify::default()
    };

    let pool = pool_of(world, host);
    let calls = calls(world);
    let sender = calls.clone();
    let publish = async move {
        let pool = pool.ok_or_else(|| format!("{host} is in no match pool"))?;
        let topic = &multi::MATCH_UNIT_MEMBER;
        sender.publish_keyed(host, pool, topic, &notify).await
    };

    calls.spawn_then(publish, move |_, sent| {
        if let Err(error) = sent {
            failed(&format!("member report of {uid} in {host}'s world"), &error);
        }
    });
}

/// The match id `uid`'s unit is pooled under: its match state's, else its last start's.
fn pool_of(world: &World, uid: Uid) -> Option<u32> {
    let player = world.resource::<PlayerIndex>().get(uid);
    let state = player.and_then(|player| world.get::<MatchState>(player));
    if let Some(target) = state.and_then(MatchState::target) {
        return Some(match_id(target));
    }

    world.get_resource::<StartedPools>()?.0.get(&uid).copied()
}

/// `pool_of`, dropping the last start: once the cancel is out nothing else needs it.
fn take_pool(world: &mut World, uid: Uid) -> Option<u32> {
    let pool = pool_of(world, uid);
    if let Some(mut started) = world.get_resource_mut::<StartedPools>() {
        started.0.remove(&uid);
    }

    pool
}

/// Drops `uid`'s last start unless its match still runs here.
fn forget_if_idle(world: &mut World, uid: Uid) {
    let player = world.resource::<PlayerIndex>().get(uid);
    let state = player.and_then(|player| world.get::<MatchState>(player));
    if state.is_some_and(|state| !state.is_idle()) {
        return;
    }

    if let Some(mut started) = world.get_resource_mut::<StartedPools>() {
        started.0.remove(&uid);
    }
}

/// `rpc` on `pool`'s partition, then `reply` of its answer into `on_match_reply` here.
///
/// A `Started` reply to an idle player sends a cancel, which still needs the last start.
fn call<Q, R>(
    world: &mut World,
    uid: Uid,
    pool: Option<u32>,
    rpc: &'static PartitionRpc<Q, R>,
    request: Q,
    reply: fn(Result<R, String>) -> MultiReply,
) where
    Q: Message + Send + Sync + 'static,
    R: Message + Send + 'static,
{
    let calls = calls(world);
    let sender = calls.clone();
    calls.spawn_then(
        async move {
            let pool = pool.ok_or_else(|| format!("{uid} is in no match pool"))?;
            sender.request_keyed(uid, pool, rpc, &request).await
        },
        move |cx, answer| {
            if let Err(error) = &answer {
                failed(&format!("match call for {uid}"), error);
            }

            let reply = reply(answer);
            let started = matches!(reply, MultiReply::Started { .. });
            on_match_reply(cx.world, uid, reply);
            if !started {
                forget_if_idle(cx.world, uid);
            }
        },
    );
}

fn failed(what: &str, error: &str) {
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("{what} failed ({count} so far): {error}");
    }
}

fn add_request(
    target: MatchTarget,
    wants_host: bool,
    players: &[MatchPlayer],
    params: &[u32],
    gcg: Option<GcgMatchDeck>,
) -> AddMatchUnitReq {
    let kind = match target {
        MatchTarget::Dungeon(_) => MatchKindBin::DUNGEON,
        MatchTarget::MpPlay(_) => MatchKindBin::MP_PLAY,
        MatchTarget::General { .. } => MatchKindBin::GENERAL,
        MatchTarget::Gcg { .. } => MatchKindBin::GCG,
    };
    AddMatchUnitReq {
        kind,
        target_id: match_id(target),
        players: players.iter().map(player_info).collect(),
        wants_host,
        gcg,
        params: params.to_vec(),
        ..AddMatchUnitReq::default()
    }
}

/// The target's own id, which picks the partition of its pool too.
fn match_id(target: MatchTarget) -> u32 {
    match target {
        MatchTarget::Dungeon(dungeon) => dungeon.0,
        MatchTarget::MpPlay(id)
        | MatchTarget::General { match_id: id, .. }
        | MatchTarget::Gcg { match_id: id } => id,
    }
}

fn player_info(player: &MatchPlayer) -> MatchPlayerInfo {
    MatchPlayerInfo {
        uid: player.uid.0,
        nickname: player.nickname.clone(),
        level: player.level,
        world_level: player.world_level,
        blacklist: player.blacklist.iter().map(|uid| uid.0).collect(),
        name_card_id: player.name_card_id,
        signature: player.signature.clone(),
        head_avatar_id: player.head_avatar_id,
        head_costume_id: player.head_costume_id,
        hide_and_seek_hider_count: player.hide_and_seek_hider_count,
        ..MatchPlayerInfo::default()
    }
}

fn match_player(info: MatchPlayerInfo) -> MatchPlayer {
    MatchPlayer {
        uid: Uid(info.uid),
        nickname: info.nickname,
        level: info.level,
        world_level: info.world_level,
        name_card_id: info.name_card_id,
        signature: info.signature,
        head_avatar_id: info.head_avatar_id,
        head_costume_id: info.head_costume_id,
        blacklist: info.blacklist.into_iter().map(Uid).collect(),
        hide_and_seek_hider_count: info.hide_and_seek_hider_count,
    }
}

/// A broker error is `FAIL`, a non-zero retcode itself.
fn answered<R>(answer: Result<R, String>, retcode: fn(&R) -> i32) -> Result<R, Retcode> {
    let rsp = answer.map_err(|_| Retcode::FAIL)?;
    match Retcode(retcode(&rsp)) {
        Retcode::SUCC => Ok(rsp),
        refused => Err(refused),
    }
}

fn added(answer: Result<AddMatchUnitRsp, String>) -> MultiReply {
    match answered(answer, |rsp| rsp.retcode) {
        Ok(rsp) => MultiReply::Started { estimate: Duration::from_millis(rsp.estimate_ms) },
        Err(retcode) => MultiReply::Failed(retcode),
    }
}

fn removed(answer: Result<RemoveMatchUnitRsp, String>) -> MultiReply {
    MultiReply::Cancelled(answered(answer, |rsp| rsp.retcode).map(drop))
}

fn confirmed(answer: Result<ConfirmMatchRsp, String>) -> MultiReply {
    MultiReply::Confirmed(answered(answer, |rsp| rsp.retcode).map(drop))
}

fn synced(answer: Result<SyncMatchUnitRsp, String>) -> MultiReply {
    MultiReply::Synced(answered(answer, |rsp| rsp.retcode).map(drop))
}

fn remove_reason(reason: RemoveReason) -> MatchRemoveReason {
    match reason {
        RemoveReason::Cancelled => MatchRemoveReason::CANCELLED,
        RemoveReason::Logout => MatchRemoveReason::LOGOUT,
        RemoveReason::Interrupted => MatchRemoveReason::INTERRUPTED,
        RemoveReason::Refused => MatchRemoveReason::REFUSED,
        RemoveReason::ConfirmTimeout => MatchRemoveReason::CONFIRM_TIMEOUT,
        RemoveReason::Finished => MatchRemoveReason::FINISHED,
        RemoveReason::Timeout => MatchRemoveReason::TIMEOUT,
        RemoveReason::Failed => MatchRemoveReason::FAILED,
        RemoveReason::Transferred => MatchRemoveReason::TRANSFERRED,
    }
}

fn from_remove_reason(reason: MatchRemoveReason) -> Option<RemoveReason> {
    let reason = match reason {
        MatchRemoveReason::CANCELLED => RemoveReason::Cancelled,
        MatchRemoveReason::LOGOUT => RemoveReason::Logout,
        MatchRemoveReason::INTERRUPTED => RemoveReason::Interrupted,
        MatchRemoveReason::REFUSED => RemoveReason::Refused,
        MatchRemoveReason::CONFIRM_TIMEOUT => RemoveReason::ConfirmTimeout,
        MatchRemoveReason::FINISHED => RemoveReason::Finished,
        MatchRemoveReason::TIMEOUT => RemoveReason::Timeout,
        MatchRemoveReason::FAILED => RemoveReason::Failed,
        MatchRemoveReason::TRANSFERRED => RemoveReason::Transferred,
        _ => return None,
    };
    Some(reason)
}

/// Multi's `match.result` pushes, one at a time, so each world sees them in multi's order.
pub(crate) async fn forward_results(
    env: RuntimeEnv,
    mut results: UnboundedReceiver<MatchResultNotify>,
) {
    while let Some(notify) = results.recv().await {
        on_match_result(&env, notify).await;
    }
}

async fn on_match_result(env: &RuntimeEnv, notify: MatchResultNotify) {
    let pushed = notify.uid;
    let duel = formed_duel(&notify);
    let Some((uid, event)) = match_event(notify) else {
        return debug!("match result for {pushed} carries no event 071 handles, dropped");
    };

    let Some(world) = env.login.locator.world_of(uid) else {
        return debug!("match result for {uid}, who is not here, skipped");
    };

    let ran = world
        .run(move |cx| match_result(cx.world, uid, event, duel))
        .await;
    if let Err(error) = ran {
        debug!("match result for {uid} skipped: {error}");
    }
}

/// Applies the match event, then settles the card game side: a refusal or a formed duel.
#[cfg(feature = "feature-gcg")]
fn match_result(world: &mut World, uid: Uid, event: MatchEvent, duel: Option<CreateGcgDuelRsp>) {
    let refused = refused_card_game(world, uid, &event);
    on_match_event(world, uid, event);
    forget_if_idle(world, uid);
    super::gcg::on_match_result(world, uid, refused, duel.as_ref());
}

/// Without feature-gcg no card game match starts, so none is refused or forms.
#[cfg(not(feature = "feature-gcg"))]
fn match_result(world: &mut World, uid: Uid, event: MatchEvent, _: Option<CreateGcgDuelRsp>) {
    on_match_event(world, uid, event);
    forget_if_idle(world, uid);
}

/// The card game match `uid` refused or let time out, read before the match state drops.
#[cfg(feature = "feature-gcg")]
fn refused_card_game(world: &World, uid: Uid, event: &MatchEvent) -> Option<u32> {
    let refusal = |reason: RemoveReason| {
        matches!(reason, RemoveReason::Refused | RemoveReason::ConfirmTimeout)
    };

    let refused = match event {
        MatchEvent::Dismissed { reason, uids, .. } => uids.contains(&uid) && refusal(*reason),
        MatchEvent::Removed { reason } => refusal(*reason),
        _ => false,
    };

    if !refused {
        return None;
    }

    let player = world.resource::<PlayerIndex>().get(uid)?;

    match world.get::<MatchState>(player)?.target()? {
        MatchTarget::Gcg { match_id } => Some(match_id),
        _ => None,
    }
}

fn formed_duel(notify: &MatchResultNotify) -> Option<CreateGcgDuelRsp> {
    match &notify.event {
        Some(Event::Formed(formed)) => formed.duel.clone(),
        _ => None,
    }
}

/// `None` for a push with no event: none at all, `Started`, or an unknown reason.
fn match_event(notify: MatchResultNotify) -> Option<(Uid, MatchEvent)> {
    let uid = Uid(notify.uid);
    let event = match notify.event? {
        Event::Started(_) => return None,
        Event::Host(_) => MatchEvent::Host,
        Event::Offered(offered) => MatchEvent::GuestOffered {
            host: Uid(offered.host_uid),
            deadline: UnixMillis(offered.deadline_ms),
        },
        Event::GuestAgreed(agreed) => MatchEvent::GuestAgreed {
            host: Uid(agreed.host_uid),
            guest: Uid(agreed.guest_uid),
        },
        Event::TeamConfirm(confirm) => MatchEvent::TeamConfirm {
            deadline: UnixMillis(confirm.deadline_ms),
            members: confirm.members.into_iter().map(match_player).collect(),
            param: confirm.param,
            ai_seat: confirm.ai_seat,
        },
        Event::Agreed(agreed) => MatchEvent::Agreed {
            agreed: agreed.agreed.into_iter().map(Uid).collect(),
        },
        Event::Dismissed(dismissed) => MatchEvent::Dismissed {
            reason: from_remove_reason(dismissed.reason)?,
            uids: dismissed.uids.into_iter().map(Uid).collect(),
            requeued: dismissed.requeued,
        },
        Event::Formed(formed) => MatchEvent::TeamFormed {
            members: formed.members.into_iter().map(Uid).collect(),
        },
        Event::Removed(removed) => {
            MatchEvent::Removed { reason: from_remove_reason(removed.reason)? }
        }
        Event::Requeued(_) => MatchEvent::Requeued,
    };

    Some((uid, event))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::Registry;
    use open_shen_feature_match::request::check_start;
    use open_shen_proto::game::{MatchType, PlayerStartMatchReq};
    use open_shen_transport::proto::{
        MatchAgreed, MatchDismissed, MatchGuestAgreed, MatchGuestOffered, MatchHost, MatchRemoved,
        MatchRequeued, MatchStarted, MatchTeamConfirm, MatchTeamFormed,
    };
    use open_shen_types::DungeonId;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::coop::arrived;
    use crate::coop::testing as coop;

    const HOST: Uid = Uid(10001);
    const GUEST: Uid = Uid(10002);

    const REASONS: [(RemoveReason, MatchRemoveReason); 9] = [
        (RemoveReason::Cancelled, MatchRemoveReason::CANCELLED),
        (RemoveReason::Logout, MatchRemoveReason::LOGOUT),
        (RemoveReason::Interrupted, MatchRemoveReason::INTERRUPTED),
        (RemoveReason::Refused, MatchRemoveReason::REFUSED),
        (
            RemoveReason::ConfirmTimeout,
            MatchRemoveReason::CONFIRM_TIMEOUT,
        ),
        (RemoveReason::Finished, MatchRemoveReason::FINISHED),
        (RemoveReason::Timeout, MatchRemoveReason::TIMEOUT),
        (RemoveReason::Failed, MatchRemoveReason::FAILED),
        (RemoveReason::Transferred, MatchRemoveReason::TRANSFERRED),
    ];

    fn player(uid: Uid) -> MatchPlayer {
        MatchPlayer {
            uid,
            nickname: format!("player {}", uid.0),
            level: 25,
            world_level: 1,
            name_card_id: 210001,
            signature: "hi".to_owned(),
            head_avatar_id: 10000007,
            head_costume_id: 0,
            blacklist: vec![Uid(30001)],
            hide_and_seek_hider_count: 2,
        }
    }

    fn info(uid: Uid) -> MatchPlayerInfo {
        MatchPlayerInfo {
            uid: uid.0,
            nickname: format!("player {}", uid.0),
            level: 25,
            world_level: 1,
            blacklist: vec![30001],
            name_card_id: 210001,
            signature: "hi".to_owned(),
            head_avatar_id: 10000007,
            head_costume_id: 0,
            hide_and_seek_hider_count: 2,
            ..MatchPlayerInfo::default()
        }
    }

    fn notify(uid: Uid, event: Event) -> MatchResultNotify {
        MatchResultNotify {
            uid: uid.0,
            event: Some(event),
            ..MatchResultNotify::default()
        }
    }

    #[test]
    fn a_start_becomes_a_unit_of_its_target_with_the_host_first() {
        let target = MatchTarget::Dungeon(DungeonId(5008));
        let request = add_request(target, true, &[player(HOST), player(GUEST)], &[], None);

        assert_eq!(request.kind, MatchKindBin::DUNGEON);
        assert_eq!(request.target_id, 5008);
        assert_eq!(request.players, [info(HOST), info(GUEST)]);
        assert!(request.wants_host);
        assert_eq!(request.gcg, None);
    }

    /// `coop::HOST` alone in its single player big world.
    fn host_world() -> (Arc<Registry>, World) {
        let registry = coop::registry();
        let mut world = coop::world(&registry, coop::HOST);
        coop::player(&mut world, &registry, coop::HOST, SceneKind::BigWorld);

        (registry, world)
    }

    #[test]
    fn a_player_in_a_closed_scene_starts_no_match_until_its_quest_opens_it() {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_feature_match::PLUGIN);
        coop::add_game(&mut registrar);
        let registry = Arc::new(registrar.finish().unwrap());
        let mut world = coop::world(&registry, coop::HOST);
        let host = coop::player(&mut world, &registry, coop::HOST, SceneKind::BigWorld);
        coop::into_firmament(&mut world, host);
        crate::seam::refresh_facts(&mut world);
        let unknown_dungeon = PlayerStartMatchReq {
            match_type: MatchType::DUNGEON,
            ..PlayerStartMatchReq::default()
        };

        let closed = check_start(&world, host, &unknown_dungeon);
        coop::open_firmament(&mut world, host);
        let opened = check_start(&world, host, &unknown_dungeon);

        let locked = Retcode::MP_SCENE_MP_IS_LOCKED_FIRMAMENT;
        assert_eq!(closed, Err(locked.into()));
        assert_eq!(opened, Err(Retcode::FAIL.into()));
    }

    #[test]
    fn a_unit_is_routed_by_its_match_state_then_by_its_last_start() {
        let (_registry, mut world) = host_world();
        assert_eq!(pool_of(&world, coop::HOST), None);

        world.init_resource::<StartedPools>();
        world
            .resource_mut::<StartedPools>()
            .0
            .insert(coop::HOST, 5008);
        assert_eq!(pool_of(&world, coop::HOST), Some(5008));

        queued_for(&mut world, MatchTarget::Gcg { match_id: 1101 });
        assert_eq!(pool_of(&world, coop::HOST), Some(1101));
    }

    fn last_start(world: &World, uid: Uid) -> Option<u32> {
        world.resource::<StartedPools>().0.get(&uid).copied()
    }

    #[test]
    fn a_last_start_is_kept_while_matching_and_forgotten_once_idle() {
        let (_registry, mut world) = host_world();
        world.init_resource::<StartedPools>();
        world
            .resource_mut::<StartedPools>()
            .0
            .insert(coop::HOST, 5008);
        queued_for(&mut world, MatchTarget::Dungeon(DungeonId(5008)));

        forget_if_idle(&mut world, coop::HOST);
        assert_eq!(last_start(&world, coop::HOST), Some(5008));

        set_state(&mut world, coop::HOST, MatchState::Idle);
        forget_if_idle(&mut world, coop::HOST);
        assert_eq!(last_start(&world, coop::HOST), None);
    }

    #[test]
    fn a_cancel_takes_the_last_start_it_is_routed_by() {
        let (_registry, mut world) = host_world();
        world.init_resource::<StartedPools>();
        world
            .resource_mut::<StartedPools>()
            .0
            .insert(coop::HOST, 5008);

        assert_eq!(take_pool(&mut world, coop::HOST), Some(5008));
        assert_eq!(pool_of(&world, coop::HOST), None);
    }

    #[test]
    fn a_start_is_refused_while_a_member_of_the_world_is_matching() {
        let (registry, mut world) = host_world();
        coop::player(&mut world, &registry, coop::GUEST, SceneKind::BigWorld);
        let members = [player(coop::HOST), player(coop::GUEST)];
        assert_eq!(matching_member(&world, coop::HOST, &members), None);

        set_state(
            &mut world,
            coop::HOST,
            queued(MatchTarget::Gcg { match_id: 1 }),
        );
        assert_eq!(matching_member(&world, coop::HOST, &members), None);

        let elsewhere = MatchTarget::Dungeon(DungeonId(5008));
        set_state(&mut world, coop::GUEST, queued(elsewhere));
        assert_eq!(
            matching_member(&world, coop::HOST, &members),
            Some(coop::GUEST)
        );
    }

    #[test]
    fn a_dungeon_start_in_a_multiplayer_world_asks_to_host() {
        let (_, mut world) = host_world();
        let dungeon = MatchTarget::Dungeon(DungeonId(5008));
        let general = MatchTarget::General { match_id: 101, param: 0 };

        let single = wants_host(&world, dungeon);
        set_mode(&mut world, WorldMode::Multi);

        assert!(!single);
        assert!(wants_host(&world, dungeon));
        assert!(!wants_host(&world, general));
    }

    #[test]
    fn a_start_with_a_guest_on_its_way_in_asks_to_host() {
        let (registry, mut world) = host_world();
        let dungeon = MatchTarget::Dungeon(DungeonId(5008));
        coop::player(&mut world, &registry, coop::GUEST, SceneKind::BigWorld);

        let unannounced = wants_host(&world, dungeon);
        arrived(&mut world, coop::GUEST);

        assert!(!unannounced);
        assert!(wants_host(&world, dungeon));
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn a_sync_carries_each_players_blacklist() {
        use open_shen_feature_social::call::{
            FriendRecord, SocialReply, SocialRequest, on_social_reply,
        };

        let (_, mut world) = host_world();
        let host = world.resource::<PlayerIndex>().get(coop::HOST).unwrap();
        let record = FriendRecord {
            blacklist: vec![Uid(40001)],
            ..FriendRecord::default()
        };

        let fetch = SocialRequest::FetchRecord { generation: 0 };
        on_social_reply(
            &mut world,
            host,
            None,
            fetch,
            Ok(SocialReply::Record(record)),
        );
        let unfilled = MatchPlayer { blacklist: Vec::new(), ..player(coop::HOST) };

        let request = sync_request(&world, coop::HOST, vec![unfilled]);

        assert_eq!(request.uid, coop::HOST.0);
        assert_eq!(request.players[0].blacklist, [40001]);
    }

    struct TargetCase {
        target: MatchTarget,
        kind: MatchKindBin,
        target_id: u32,
    }

    #[test]
    fn each_target_maps_to_its_match_kind_and_id() {
        let general = MatchTarget::General { match_id: 101, param: 7 };
        let cases = [
            TargetCase {
                target: MatchTarget::Dungeon(DungeonId(5008)),
                kind: MatchKindBin::DUNGEON,
                target_id: 5008,
            },
            TargetCase {
                target: MatchTarget::MpPlay(3),
                kind: MatchKindBin::MP_PLAY,
                target_id: 3,
            },
            TargetCase {
                target: general,
                kind: MatchKindBin::GENERAL,
                target_id: 101,
            },
            TargetCase {
                target: MatchTarget::Gcg { match_id: 2 },
                kind: MatchKindBin::GCG,
                target_id: 2,
            },
        ];
        for case in cases {
            let request = add_request(case.target, false, &[player(HOST)], &[], None);
            assert_eq!(request.kind, case.kind, "{:?}", case.target);
            assert_eq!(request.target_id, case.target_id, "{:?}", case.target);
        }
    }

    #[test]
    fn a_unit_carries_its_params_and_each_players_hider_count() {
        let general = MatchTarget::General { match_id: 1001, param: 0 };

        let request = add_request(
            general,
            false,
            &[player(HOST)],
            &[1_001_039, 1_001_040],
            None,
        );

        assert_eq!(request.params, [1_001_039, 1_001_040]);
        assert_eq!(request.players[0].hide_and_seek_hider_count, 2);
        assert_eq!(match_player(request.players[0].clone()), player(HOST));
    }

    #[test]
    fn every_remove_reason_maps_to_its_bin() {
        for (reason, bin) in REASONS {
            assert_eq!(remove_reason(reason), bin);
        }
    }

    fn timed_out<R>() -> Result<R, String> {
        Err("timed out".to_owned())
    }

    #[test]
    fn an_added_unit_starts_with_its_estimate() {
        let started = AddMatchUnitRsp { estimate_ms: 90_000, ..AddMatchUnitRsp::default() };
        let estimate = Duration::from_secs(90);
        assert_eq!(added(Ok(started)), MultiReply::Started { estimate });
    }

    #[test]
    fn a_refused_add_fails_with_multis_retcode() {
        let refused = AddMatchUnitRsp {
            retcode: Retcode::MATCH_ALREADY_IN_MATCH.0,
            ..AddMatchUnitRsp::default()
        };
        let failed = MultiReply::Failed(Retcode::MATCH_ALREADY_IN_MATCH);
        assert_eq!(added(Ok(refused)), failed);
    }

    #[test]
    fn a_broker_error_is_a_failure_in_every_reply() {
        let fail = Err(Retcode::FAIL);

        assert_eq!(added(timed_out()), MultiReply::Failed(Retcode::FAIL));
        assert_eq!(removed(timed_out()), MultiReply::Cancelled(fail));
        assert_eq!(confirmed(timed_out()), MultiReply::Confirmed(fail));
        assert_eq!(synced(timed_out()), MultiReply::Synced(fail));
    }

    #[test]
    fn a_cancel_multi_held_no_unit_for_answers_its_retcode() {
        let unknown = RemoveMatchUnitRsp {
            retcode: Retcode::MATCH_NOT_IN_MATCH.0,
            ..RemoveMatchUnitRsp::default()
        };
        let no_unit = MultiReply::Cancelled(Err(Retcode::MATCH_NOT_IN_MATCH));
        assert_eq!(removed(Ok(unknown)), no_unit);
    }

    #[test]
    fn a_successful_confirm_is_confirmed() {
        let confirmed_rsp = Ok(ConfirmMatchRsp::default());
        assert_eq!(confirmed(confirmed_rsp), MultiReply::Confirmed(Ok(())));
    }

    /// The event `match_event` makes of `event` pushed for `GUEST`.
    fn converted(event: Event) -> Option<MatchEvent> {
        let (uid, event) = match_event(notify(GUEST, event))?;
        assert_eq!(uid, GUEST);

        Some(event)
    }

    #[test]
    fn a_host_push_is_the_host_event() {
        let host = Event::Host(MatchHost::default());
        assert_eq!(converted(host), Some(MatchEvent::Host));
    }

    #[test]
    fn a_guest_offer_carries_its_host_and_deadline() {
        let offered = MatchGuestOffered {
            host_uid: HOST.0,
            deadline_ms: 1_700_000_030_000,
            ..MatchGuestOffered::default()
        };
        let expected = MatchEvent::GuestOffered {
            host: HOST,
            deadline: UnixMillis(1_700_000_030_000),
        };

        assert_eq!(converted(Event::Offered(offered)), Some(expected));
    }

    #[test]
    fn a_guest_agreement_names_the_host_and_the_guest() {
        let agreed = MatchGuestAgreed {
            host_uid: HOST.0,
            guest_uid: GUEST.0,
            ..MatchGuestAgreed::default()
        };
        let expected = MatchEvent::GuestAgreed { host: HOST, guest: GUEST };
        assert_eq!(converted(Event::GuestAgreed(agreed)), Some(expected));
    }

    #[test]
    fn a_team_confirm_lists_its_members_as_match_players() {
        let confirm = MatchTeamConfirm {
            team_id: 1,
            match_id: 2,
            deadline_ms: 1_700_000_060_000,
            members: vec![info(HOST), info(GUEST)],
            param: 1_001_039,
            ..MatchTeamConfirm::default()
        };
        let expected = MatchEvent::TeamConfirm {
            deadline: UnixMillis(1_700_000_060_000),
            members: vec![player(HOST), player(GUEST)],
            param: 1_001_039,
            ai_seat: false,
        };

        assert_eq!(converted(Event::TeamConfirm(confirm)), Some(expected));
    }

    #[test]
    fn a_card_game_ai_team_confirm_keeps_its_ai_seat() {
        let confirm = MatchTeamConfirm {
            team_id: 1,
            match_id: 104,
            deadline_ms: 1_700_000_060_000,
            members: vec![info(HOST)],
            ai_seat: true,
            ..MatchTeamConfirm::default()
        };
        let expected = MatchEvent::TeamConfirm {
            deadline: UnixMillis(1_700_000_060_000),
            members: vec![player(HOST)],
            param: 0,
            ai_seat: true,
        };

        assert_eq!(converted(Event::TeamConfirm(confirm)), Some(expected));
    }

    #[test]
    fn agrees_keep_the_ai_seat_as_uid_zero() {
        let agreed = MatchAgreed {
            team_id: 1,
            agreed: vec![HOST.0, 0],
            ..MatchAgreed::default()
        };
        let expected = MatchEvent::Agreed { agreed: vec![HOST, Uid(0)] };
        assert_eq!(converted(Event::Agreed(agreed)), Some(expected));
    }

    #[test]
    fn a_dismissal_carries_its_reason_the_refusers_and_the_requeue() {
        let dismissed = MatchDismissed {
            team_id: 1,
            reason: MatchRemoveReason::REFUSED,
            uids: vec![GUEST.0],
            requeued: true,
            ..MatchDismissed::default()
        };
        let expected = MatchEvent::Dismissed {
            reason: RemoveReason::Refused,
            uids: vec![GUEST],
            requeued: true,
        };

        assert_eq!(converted(Event::Dismissed(dismissed)), Some(expected));
    }

    #[test]
    fn a_formed_team_lists_its_members() {
        let formed = MatchTeamFormed {
            team_id: 1,
            members: vec![HOST.0, GUEST.0],
            ..MatchTeamFormed::default()
        };
        let expected = MatchEvent::TeamFormed { members: vec![HOST, GUEST] };
        assert_eq!(converted(Event::Formed(formed)), Some(expected));
    }

    #[test]
    fn every_removal_reason_reaches_the_removed_event() {
        for (reason, bin) in REASONS {
            let removed = MatchRemoved { reason: bin, ..MatchRemoved::default() };
            let expected = MatchEvent::Removed { reason };
            assert_eq!(converted(Event::Removed(removed)), Some(expected));
        }
    }

    fn queued(target: MatchTarget) -> MatchState {
        MatchState::Queued {
            target,
            params: Vec::new(),
            begin: UnixMillis(0),
            estimate: Duration::ZERO,
        }
    }

    fn set_state(world: &mut World, uid: Uid, state: MatchState) {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        world.entity_mut(player).insert(state);
    }

    fn queued_for(world: &mut World, target: MatchTarget) {
        set_state(world, coop::HOST, queued(target));
    }

    #[cfg(feature = "feature-gcg")]
    fn dismissed(reason: RemoveReason, uids: Vec<Uid>) -> MatchEvent {
        MatchEvent::Dismissed { reason, uids, requeued: false }
    }

    #[cfg(feature = "feature-gcg")]
    #[test]
    fn only_a_refusal_or_a_timeout_of_a_card_game_match_names_its_match() {
        let (_, mut world) = host_world();
        queued_for(&mut world, MatchTarget::Gcg { match_id: 101 });
        let refused = |world: &World, event| refused_card_game(world, coop::HOST, &event);

        let mine = dismissed(RemoveReason::Refused, vec![coop::HOST]);
        assert_eq!(refused(&world, mine.clone()), Some(101));
        let other = dismissed(RemoveReason::Refused, vec![coop::GUEST]);
        assert_eq!(refused(&world, other), None);
        let cancelled = dismissed(RemoveReason::Cancelled, vec![coop::HOST]);
        assert_eq!(refused(&world, cancelled), None);
        let timed_out = MatchEvent::Removed { reason: RemoveReason::ConfirmTimeout };
        assert_eq!(refused(&world, timed_out), Some(101));
        queued_for(&mut world, MatchTarget::Dungeon(DungeonId(5008)));
        assert_eq!(refused(&world, mine), None);
    }

    #[test]
    fn a_formed_push_carries_the_teams_duel_and_no_other_push_does() {
        let formed = MatchTeamFormed {
            team_id: 1,
            members: vec![HOST.0, GUEST.0],
            duel: Some(CreateGcgDuelRsp {
                duel_id: 9,
                verify_code: 4,
                ..CreateGcgDuelRsp::default()
            }),
            ..MatchTeamFormed::default()
        };

        let duel = formed_duel(&notify(GUEST, Event::Formed(formed))).unwrap();

        assert_eq!((duel.duel_id, duel.verify_code), (9, 4));
        let requeued = notify(GUEST, Event::Requeued(MatchRequeued::default()));
        assert!(formed_duel(&requeued).is_none());
    }

    #[test]
    fn a_requeue_push_is_the_requeued_event() {
        let requeued = Event::Requeued(MatchRequeued::default());
        assert_eq!(converted(requeued), Some(MatchEvent::Requeued));
    }

    #[test]
    fn a_push_without_an_event_is_dropped() {
        let empty = MatchResultNotify { uid: GUEST.0, ..MatchResultNotify::default() };
        assert_eq!(match_event(empty), None);
    }

    #[test]
    fn a_started_push_is_dropped() {
        let started = Event::Started(MatchStarted::default());
        assert_eq!(converted(started), None);
    }

    #[test]
    fn a_removal_without_a_reason_is_dropped() {
        let removed = Event::Removed(MatchRemoved::default());
        assert_eq!(converted(removed), None);
    }
}
