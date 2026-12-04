//! The card game glue: feature-gcg's duel intents on `gcg.duel.*`, its pushes and its settles.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::{
    Entity, GameData, Outbox, PlayerIndex, PlayerUid, Registrar, Resource, World,
    request as push_intent,
};
use open_shen_feature_gcg::challenge::{DuelStats, Settle};
use open_shen_feature_gcg::duel::{self, Created, DuelPlan, DuelProfile, MatchDuel, OpAnswer};
use open_shen_feature_gcg::intent::{
    AskDuel, BackToDuel, CreateDuel, CreateInviteDuel, ForwardDuelInit, ForwardDuelOperation,
    ForwardPickCall, GiveUpDuel, LeaveDungeon,
};
use open_shen_feature_gcg::matching::{
    MatchSeat, QueuedMatch, check_can_match, is_arena_match, refusal_end, refuse_match,
};
use open_shen_feature_gcg::model::{
    BusinessType, ChallengeId, GameId, GcgActiveDuel, GcgCardId, GcgDeck, GcgProgress,
};
use open_shen_feature_gcg::pick::{self, PickCall, PickStart};
use open_shen_feature_match::match_state::{MatchState, MatchTarget};
use open_shen_feature_match::request::{CardGameCheck, MatchRefusal};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    GCGAskDuelRsp, GCGBackToDuelRsp, GCGGameBriefData, GCGGameBriefDataNotify,
};
use open_shen_protobuf::Message;
use open_shen_resources::GcgChallengeRow;
use open_shen_transport::catalogue::{game, multi};
use open_shen_transport::proto::{
    CreateGcgDuelReq, CreateGcgDuelRsp, GamePayload, GcgAskDuelReq, GcgAskDuelRsp,
    GcgBackToDuelReq, GcgDuelChallenge, GcgDuelStats, GcgGiveUpReq, GcgGmReq, GcgInitFinishNotify,
    GcgMatchDeck, GcgOperateNotify, GcgPickAction, GcgPickCallReq, GcgPickStart, GcgPlayerData,
    GcgPushNotify, GcgSettle, OfflineOp, offline_op,
};
use open_shen_transport::{BrokerError, Delivery, PartitionRpc, PartitionTopic};
use open_shen_types::{Retcode, Uid};
use open_shen_world_dungeon::{QuitReason, quit};
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use super::calls;
use super::mp::{in_turn, login_epoch};
use crate::runtime::RuntimeEnv;
use crate::save::offline::OfflineOpRejected;

static PUBLISH_FAILURES: AtomicU32 = AtomicU32::new(0);

/// Runtime only: the world's last duel publish, which the next one waits for.
#[derive(Resource, Default)]
struct LastDuelPublish(Option<oneshot::Receiver<()>>);

pub(crate) fn register(r: &mut Registrar) {
    r.on_intent(create_duel);
    r.on_intent(create_invite_duel);
    r.on_intent(forward_init);
    r.on_intent(forward_operation);
    r.on_intent(ask_duel);
    r.on_intent(back_to_duel);
    r.on_intent(give_up_duel);
    r.on_intent(forward_pick_call);
    if r.has(open_shen_world_dungeon::PLUGIN.name) {
        r.on_intent(leave_dungeon);
    }
    r.init_world(|world, _| {
        world.insert_resource(CardGameCheck {
            check: Some(card_game_check),
        });
        world.insert_resource(QueuedMatch {
            of: Some(queued_card_game_match),
        });
    });
}

fn queued_card_game_match(world: &World, player: Entity) -> Option<u32> {
    match world.get::<MatchState>(player)?.target()? {
        MatchTarget::Gcg { match_id } => Some(match_id),
        _ => None,
    }
}

/// 074's `check_can_match` in 071's start answer, with the ban or punishment end it names.
fn card_game_check(world: &World, player: Entity, match_id: u32) -> Result<(), MatchRefusal> {
    let Err(retcode) = check_can_match(world, player, match_id) else {
        return Ok(());
    };
    let progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    let punish_end = refusal_end(&progress, match_id, retcode);

    Err(MatchRefusal {
        retcode,
        punish_end,
    })
}

/// Subscribes before returning; reads never wait on a world, as a full subscription drops pushes.
pub(crate) async fn start(
    env: RuntimeEnv,
    stop: CancellationToken,
) -> Result<JoinHandle<()>, BrokerError> {
    let broker = &env.broker;
    let route = broker.topic_to(&game::PUSH_GCG, broker.identity().id);
    let mut pushes = broker.subscribe(&route, Delivery::Fanout).await?;

    let (queue, queued) = mpsc::unbounded_channel();
    env.login.spawn(forward_pushes(env.clone(), queued));

    Ok(tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => break,
                Some(push) = pushes.next() => {
                    if queue.send(push.message).is_err() {
                        debug!("duel push dropped: its forwarder stopped");
                    }
                }
            }
        }
    }))
}

/// One push at a time, so each world sees a duel's packets in multi's order.
async fn forward_pushes(env: RuntimeEnv, mut pushes: UnboundedReceiver<GcgPushNotify>) {
    while let Some(notify) = pushes.recv().await {
        deliver(&env, notify).await;
    }
}

async fn deliver(env: &RuntimeEnv, notify: GcgPushNotify) {
    let ended = notify.pick_ended.then_some(notify.duel_id);
    let duel = notify.duel.clone();
    let (uid, packets, answer) = pushed(notify);
    let Some(world) = env.login.locator.world_of(uid) else {
        return debug!("duel push for {uid}, who is not here, dropped");
    };

    let ran = world
        .run(move |cx| {
            duel::on_push(cx.world, uid, packets, answer);
            if let Some(draft_id) = ended {
                end_draft(cx.world, uid, draft_id, duel.as_ref());
            }
        })
        .await;
    if let Err(error) = ran {
        debug!("duel push for {uid} dropped: {error}");
    }
}

/// Only the draft the seat is linked to, so an older draft's end leaves a newer one alone.
fn end_draft(world: &mut World, uid: Uid, draft_id: u32, duel: Option<&CreateGcgDuelRsp>) {
    if !pick::on_remote_ended(world, uid, draft_id) {
        return debug!("end of draft {draft_id} for {uid}, not linked to it, dropped");
    }
    if let Some(duel) = duel {
        duel::on_match_formed(world, uid, match_duel(duel));
    }
}

/// `GcgSettle`: multi's result for one seat, as feature-gcg's plain `Settle`.
pub(crate) fn apply_settle(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::GcgSettle(settle)) = &op.op else {
        return Err(OfflineOpRejected("not a card game settle".to_owned()));
    };
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return Err(OfflineOpRejected("the player has no uid".to_owned()));
    };

    duel::apply_settle(world, uid, &settle_of(settle));

    Ok(())
}

/// A create multi never answered still answers the start, or its link blocks every later one.
fn create_duel(world: &mut World, mut intent: CreateDuel) {
    if let Some(give_up) = intent.give_up.take() {
        give_up_then(world, give_up, move |world| create_duel(world, intent));
        return;
    }

    let request = create_request(&intent);
    let CreateDuel { uid, plan, .. } = intent;
    calls(world).call(&multi::GCG_DUEL_CREATE, uid, request, move |cx, reply| {
        duel::on_created(cx.world, uid, created(reply, plan));
    });
}

/// Both seats play on this game; each hears the one reply. The create waits for every give up.
fn create_invite_duel(world: &mut World, mut intent: CreateInviteDuel) {
    if !intent.give_ups.is_empty() {
        let give_up = intent.give_ups.remove(0);
        give_up_then(world, give_up, move |world| {
            create_invite_duel(world, intent)
        });
        return;
    }

    let request = invite_request(&intent);
    let seats = [intent.host, intent.guest];
    calls(world).call(
        &multi::GCG_DUEL_CREATE,
        intent.host,
        request,
        move |cx, reply| {
            let duel = match_duel(&create_answer(reply));
            for uid in seats {
                duel::on_invite_formed(cx.world, uid, duel.clone());
            }
        },
    );
}

fn forward_init(world: &mut World, intent: ForwardDuelInit) {
    let game = calls(world).server_id().get();
    let notify = init_notify(&intent, game);
    publish_in_turn(
        world,
        intent.uid,
        intent.duel_id,
        &multi::GCG_DUEL_INIT,
        notify,
    );
}

fn forward_operation(world: &mut World, intent: ForwardDuelOperation) {
    let (uid, duel_id) = (intent.uid, intent.duel_id);
    let game = calls(world).server_id().get();
    let notify = operate_notify(intent, game);
    publish_in_turn(world, uid, duel_id, &multi::GCG_DUEL_OPERATE, notify);
}

/// Official `onGCGAskDuelReq`; a duel multi lost is forgotten and its table left.
fn ask_duel(world: &mut World, intent: AskDuel) {
    let AskDuel {
        uid,
        duel_id,
        verify_code,
    } = intent;
    let request = GcgAskDuelReq {
        duel_id,
        verify_code,
        uid: uid.0,
        ..GcgAskDuelReq::default()
    };

    call_duel(
        world,
        uid,
        duel_id,
        &multi::GCG_DUEL_ASK,
        request,
        move |world, reply| ask_replied(world, intent, reply),
    );
}

/// The queued ask is always answered; only a reply for the duel still played may end it.
fn ask_replied(world: &mut World, intent: AskDuel, reply: Result<GcgAskDuelRsp, String>) {
    let AskDuel {
        uid,
        duel_id,
        verify_code,
    } = intent;
    let (answer, retcode) = ask_answer(reply);
    let current = is_current(world, uid, duel_id, verify_code);
    duel::on_ask_reply(world, uid, answer);

    if retcode == Retcode::GCG_BACK_DUEL_NO_GAME && current {
        duel::on_back_reply(world, uid, retcode);
        push_intent(world, LeaveDungeon { uid });
    }
}

fn back_to_duel(world: &mut World, intent: BackToDuel) {
    let BackToDuel {
        ctx,
        duel_id,
        verify_code,
    } = intent;
    let uid = ctx.uid;
    let request = GcgBackToDuelReq {
        duel_id,
        verify_code,
        uid: uid.0,
        ..GcgBackToDuelReq::default()
    };

    call_duel(
        world,
        uid,
        duel_id,
        &multi::GCG_DUEL_BACK,
        request,
        move |world, reply| back_replied(world, intent, reply.map(|rsp| rsp.retcode)),
    );
}

/// Always answered, as official; a lingering finished room says `SUCC`, so check the duel.
fn back_replied(world: &mut World, intent: BackToDuel, reply: Result<i32, String>) {
    let BackToDuel {
        ctx,
        duel_id,
        verify_code,
    } = intent;
    let uid = ctx.uid;
    let retcode = answered(reply, duel_id);
    if is_current(world, uid, duel_id, verify_code) {
        duel::on_back_reply(world, uid, retcode);
    } else {
        debug!("back to duel {duel_id} of {uid} answered after it ended, not rejoined");
    }

    let rsp = GCGBackToDuelRsp {
        retcode: retcode.0,
        ..GCGBackToDuelRsp::default()
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// Multi settles a duel it ends; one it no longer holds is only forgotten here.
fn give_up_duel(world: &mut World, intent: GiveUpDuel) {
    give_up_then(world, intent, |_| {});
}

/// `then` runs on the reply or its failure; a room multi answered for is unseated by then.
fn give_up_then(world: &World, intent: GiveUpDuel, then: impl FnOnce(&mut World) + Send + 'static) {
    let GiveUpDuel {
        uid,
        duel_id,
        verify_code,
    } = intent;
    let request = GcgGiveUpReq {
        duel_id,
        verify_code,
        uid: uid.0,
        ..GcgGiveUpReq::default()
    };

    call_duel(
        world,
        uid,
        duel_id,
        &multi::GCG_DUEL_GIVE_UP,
        request,
        move |world, reply| {
            give_up_replied(world, intent, reply.map(|rsp| rsp.retcode));
            then(world);
        },
    );
}

fn give_up_replied(world: &mut World, intent: GiveUpDuel, reply: Result<i32, String>) {
    let GiveUpDuel {
        uid,
        duel_id,
        verify_code,
    } = intent;
    let retcode = answered(reply, duel_id);
    if retcode == Retcode::GCG_BACK_DUEL_NO_GAME && is_current(world, uid, duel_id, verify_code) {
        duel::on_back_reply(world, uid, retcode);
    }
}

/// A seat's call into its draft in multi; the reply answers the request it came from.
fn forward_pick_call(world: &mut World, intent: ForwardPickCall) {
    let ForwardPickCall {
        ctx,
        draft_id,
        call,
    } = intent;
    let (action, list) = match &call {
        PickCall::Select(list) => (GcgPickAction::SELECT, list.clone()),
        PickCall::Confirm(list) => (GcgPickAction::CONFIRM, list.clone()),
        PickCall::Detail => (GcgPickAction::DETAIL, Vec::new()),
        PickCall::GiveUp => (GcgPickAction::GIVE_UP, Vec::new()),
        PickCall::Rejoin => (GcgPickAction::REJOIN, Vec::new()),
    };
    let request = GcgPickCallReq {
        draft_id,
        uid: ctx.uid.0,
        action,
        list,
        login_epoch: login_epoch(world, ctx.player),
        ..GcgPickCallReq::default()
    };

    call_duel(
        world,
        ctx.uid,
        draft_id,
        &multi::GCG_PICK_CALL,
        request,
        move |world, reply| {
            let reply = reply.map(|rsp| (Retcode(rsp.retcode), rsp.list));
            pick::on_call_reply(world, &ctx, draft_id, &call, reply);
        },
    );
}

/// The console's `gcg hp` and `gcg dice` on multi's room; the console has answered already.
pub(crate) fn gm_duel(world: &World, uid: Uid, request: GcgGmReq) {
    let duel_id = request.duel_id;

    call_duel(
        world,
        uid,
        duel_id,
        &multi::GCG_DUEL_GM,
        request,
        move |_, reply| match reply.map(|rsp| Retcode(rsp.retcode)) {
            Ok(Retcode::SUCC) => debug!("console change to duel {duel_id} of {uid} applied"),
            Ok(retcode) => warn!("console change to duel {duel_id} of {uid} refused: {retcode:?}"),
            Err(error) => warn!("console change to duel {duel_id} of {uid} not answered: {error}"),
        },
    );
}

/// A reply for a duel the player has since settled, or left for a newer one, is stale.
fn is_current(world: &World, uid: Uid, duel_id: u32, verify_code: u32) -> bool {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return false;
    };

    world
        .get::<GcgActiveDuel>(player)
        .is_some_and(|active| active.duel_id == duel_id && active.verify_code == verify_code)
}

/// The settle screen's exit, run as the client's own dungeon quit.
fn leave_dungeon(world: &mut World, intent: LeaveDungeon) {
    let uid = intent.uid;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("{uid} left the world before leaving the duel table");
    };

    if let Err(error) = quit(world, player, QuitReason::Client) {
        debug!("{uid} has no duel table to leave: {error}");
    }
}

/// `rpc` on the duel's partition, then `then` on this world with multi's answer.
fn call_duel<Q, R>(
    world: &World,
    uid: Uid,
    duel_id: u32,
    rpc: &'static PartitionRpc<Q, R>,
    request: Q,
    then: impl FnOnce(&mut World, Result<R, String>) + Send + 'static,
) where
    Q: Message + Send + Sync + 'static,
    R: Message + Send + 'static,
{
    let calls = calls(world);
    let sender = calls.clone();
    calls.spawn_then(
        async move { sender.request_keyed(uid, duel_id, rpc, &request).await },
        move |cx, reply| then(cx.world, reply),
    );
}

/// One world's duel publishes go out in order, so multi applies operations as they were sent.
fn publish_in_turn<M>(
    world: &mut World,
    uid: Uid,
    duel_id: u32,
    topic: &'static PartitionTopic<M>,
    message: M,
) where
    M: Message + Send + Sync + 'static,
{
    let calls = calls(world);
    let (done, finished) = oneshot::channel();
    let mut last = world.get_resource_or_insert_with(LastDuelPublish::default);
    let previous = last.0.replace(finished);

    let sender = calls.clone();
    let publish = async move { sender.publish_keyed(uid, duel_id, topic, &message).await };
    calls.spawn_then(in_turn(previous, publish, done), move |_, sent| {
        let Err(error) = sent else {
            return;
        };
        let count = PUBLISH_FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!("duel {duel_id} message of {uid} not published ({count} so far): {error}");
        }
    });
}

/// A call multi never answered reads as `FAIL`.
fn answered(reply: Result<i32, String>, duel_id: u32) -> Retcode {
    reply.map_or_else(
        |error| {
            debug!("duel {duel_id} call not answered: {error}");
            Retcode::FAIL
        },
        Retcode,
    )
}

fn create_request(intent: &CreateDuel) -> CreateGcgDuelReq {
    let CreateDuel {
        uid, plan, player, ..
    } = intent;
    let business_type = u32::try_from(plan.business.wire().0)
        .expect("every offered GCGGameBusinessType is positive");
    let forbid = plan.forbid_finish_challenges.iter();
    let player = GcgPlayerData {
        forbid_finish_challenges: forbid.map(|challenge| challenge.0).collect(),
        challenges: plan.challenges.iter().map(duel_challenge).collect(),
        ..seat(*uid, &plan.deck, plan.fixed_deck, player)
    };

    let ai_seat = plan
        .opponent
        .as_ref()
        .map(|deck| seat(Uid(0), deck, true, &DuelProfile::default()));

    CreateGcgDuelReq {
        business_type,
        game_id: plan.game_id.0,
        custom_params: plan.custom_params.clone(),
        players: vec![player],
        ai_seat,
        ai_hp_bonus: plan.ai_hp_bonus,
        ..CreateGcgDuelReq::default()
    }
}

/// Official `fillGCGChallengeData`: the row as the duel tracks it.
fn duel_challenge(row: &GcgChallengeRow) -> GcgDuelChallenge {
    GcgDuelChallenge {
        id: row.id,
        challenge_type: row.challenge_type.clone(),
        progress: row.progress,
        ..GcgDuelChallenge::default()
    }
}

fn invite_request(intent: &CreateInviteDuel) -> CreateGcgDuelReq {
    let business_type = u32::try_from(BusinessType::Pvp.wire().0)
        .expect("every offered GCGGameBusinessType is positive");
    let host = &intent.host_seat;
    let guest = &intent.guest_seat;

    CreateGcgDuelReq {
        business_type,
        game_id: intent.game_id.0,
        players: vec![
            seat(intent.host, &host.deck, false, &host.player),
            seat(intent.guest, &guest.deck, false, &guest.player),
        ],
        ..CreateGcgDuelReq::default()
    }
}

/// `game` 0 makes multi seat the player on the game that sent the create.
fn seat(uid: Uid, deck: &GcgDeck, fixed_deck: bool, player: &DuelProfile) -> GcgPlayerData {
    let ids = |cards: &[GcgCardId]| -> Vec<u32> { cards.iter().map(|card| card.0).collect() };

    GcgPlayerData {
        uid: uid.0,
        nickname: player.nickname.clone(),
        head_avatar_id: player.head_avatar_id,
        head_costume_id: player.head_costume_id,
        characters: ids(&deck.characters),
        cards: ids(&deck.cards),
        card_faces: deck
            .card_faces
            .iter()
            .map(|(card, face)| (card.0, *face))
            .collect(),
        card_back_id: deck.card_back,
        field_id: deck.field,
        fixed_deck,
        ..GcgPlayerData::default()
    }
}

/// `GcgMatchDeck.deck` is the encoded `GcgPlayerData` multi seats once a team forms.
pub(super) fn match_deck(world: &World, uid: Uid, match_id: u32) -> Result<GcgMatchDeck, Retcode> {
    let player = world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(Retcode::FAIL)?;
    let MatchSeat {
        deck,
        player,
        game_id,
    } = check_can_match(world, player, match_id)?;
    let tables = world.resource::<GameData>().0.gcg();
    let pick = tables
        .games
        .get(game_id.0)
        .is_some_and(|game| game.mode_type.is_pick());
    let business = if is_arena_match(tables, match_id) {
        BusinessType::Arena
    } else {
        BusinessType::Match
    };
    let business_type = u32::try_from(business.wire().0).expect("business types are positive");

    Ok(GcgMatchDeck {
        deck: seat(uid, &deck, false, &player).encode_to_vec(),
        game_id: game_id.0,
        pick,
        business_type,
        ..GcgMatchDeck::default()
    })
}

/// A refused card game match punishes; a formed team's duel, or its pick draft, takes the player.
pub(super) fn on_match_result(
    world: &mut World,
    uid: Uid,
    refused: Option<u32>,
    duel: Option<&CreateGcgDuelRsp>,
) {
    if let Some(match_id) = refused {
        refuse_match(world, uid, match_id);
    }
    let Some(rsp) = duel else {
        return;
    };
    match &rsp.pick {
        Some(start) => pick::on_match_formed(world, uid, &pick_start(start)),
        None => duel::on_match_formed(world, uid, match_duel(rsp)),
    }
}

fn pick_start(start: &GcgPickStart) -> PickStart {
    PickStart {
        match_id: start.match_id,
        game_id: start.game_id,
        draft_id: start.draft_id,
        playable: start.groups.iter().copied().collect(),
    }
}

/// A formed card game team's duel, as multi created it before the push.
fn match_duel(rsp: &CreateGcgDuelRsp) -> MatchDuel {
    MatchDuel {
        retcode: Retcode(rsp.retcode),
        duel_id: rsp.duel_id,
        verify_code: rsp.verify_code,
        brief: rsp.brief.as_ref().and_then(brief_data),
    }
}

/// A create multi never answered reads as `FAIL`.
fn create_answer(reply: Result<CreateGcgDuelRsp, String>) -> CreateGcgDuelRsp {
    reply.unwrap_or_else(|error| {
        warn!("duel create not answered: {error}");
        CreateGcgDuelRsp {
            retcode: Retcode::FAIL.0,
            ..CreateGcgDuelRsp::default()
        }
    })
}

fn created(reply: Result<CreateGcgDuelRsp, String>, plan: DuelPlan) -> Created {
    let rsp = create_answer(reply);
    let brief = rsp.brief.as_ref().and_then(brief_data);

    Created {
        retcode: Retcode(rsp.retcode),
        duel_id: rsp.duel_id,
        verify_code: rsp.verify_code,
        brief,
        plan,
    }
}

/// Multi sends the whole `GCGGameBriefDataNotify`; feature-gcg builds its own around the data.
fn brief_data(payload: &GamePayload) -> Option<GCGGameBriefData> {
    let packet = payload
        .to_packet()
        .inspect_err(|error| debug!("duel brief dropped: {error}"))
        .ok()?;
    GCGGameBriefDataNotify::try_from(packet)
        .ok()?
        .gcg_brief_data
}

fn init_notify(intent: &ForwardDuelInit, game: u32) -> GcgInitFinishNotify {
    GcgInitFinishNotify {
        duel_id: intent.duel_id,
        verify_code: intent.verify_code,
        uid: intent.uid.0,
        game,
        ..GcgInitFinishNotify::default()
    }
}

fn operate_notify(intent: ForwardDuelOperation, game: u32) -> GcgOperateNotify {
    let request = GamePayload::from_packet(&Packet::from(intent.request));
    GcgOperateNotify {
        duel_id: intent.duel_id,
        verify_code: intent.verify_code,
        uid: intent.uid.0,
        request: Some(request),
        game,
        ..GcgOperateNotify::default()
    }
}

/// A packet this build cannot decode is dropped alone; the rest keep their order.
fn pushed(notify: GcgPushNotify) -> (Uid, Vec<Packet>, Option<OpAnswer>) {
    let uid = Uid(notify.uid);
    let mut packets = Vec::with_capacity(notify.packets.len());
    for payload in &notify.packets {
        match payload.to_packet() {
            Ok(packet) => packets.push(packet),
            Err(error) => debug!("duel {} packet for {uid} dropped: {error}", notify.duel_id),
        }
    }
    let answer = notify.answer.map(|answer| OpAnswer {
        op_seq: answer.op_seq,
        retcode: Retcode(answer.retcode),
    });

    (uid, packets, answer)
}

/// Multi's board for the client, or a bare `GCGAskDuelRsp` saying why there is none.
fn ask_answer(reply: Result<GcgAskDuelRsp, String>) -> (Packet, Retcode) {
    let rsp = reply.unwrap_or_else(|error| {
        debug!("duel ask not answered: {error}");
        GcgAskDuelRsp {
            retcode: Retcode::FAIL.0,
            ..GcgAskDuelRsp::default()
        }
    });
    let retcode = Retcode(rsp.retcode);
    let board = rsp.duel.as_ref().and_then(|duel| duel.to_packet().ok());
    if let Some(board) = board.filter(|_| retcode.is_success()) {
        return (board, retcode);
    }

    let refused = if retcode.is_success() {
        Retcode::FAIL
    } else {
        retcode
    };
    let rsp = GCGAskDuelRsp {
        retcode: refused.0,
        ..GCGAskDuelRsp::default()
    };

    (Packet::from(rsp), refused)
}

fn settle_of(settle: &GcgSettle) -> Settle {
    Settle {
        duel_id: settle.duel_id,
        verify_code: settle.verify_code,
        business_type: settle.business_type,
        game_id: GameId(settle.game_id),
        is_win: settle.is_win,
        end_reason: settle.end_reason,
        rounds: settle.rounds,
        custom_params: settle.custom_params.clone(),
        stats: settle.stats.as_ref().map(stats_of).unwrap_or_default(),
        character_cards: settle
            .character_cards
            .iter()
            .copied()
            .map(GcgCardId)
            .collect(),
        defeated_opponent_cards: settle
            .defeated_opponent_cards
            .iter()
            .copied()
            .map(GcgCardId)
            .collect(),
        winner_controller: settle.winner_controller,
        forbid_finish_challenges: settle
            .forbid_finish_challenges
            .iter()
            .copied()
            .map(ChallengeId)
            .collect(),
    }
}

fn stats_of(stats: &GcgDuelStats) -> DuelStats {
    DuelStats {
        defeated_characters: stats.defeated_characters,
        alive_hp_sum: stats.alive_hp_sum,
        damage_taken: stats.damage_taken,
        healing_received: stats.healing_received,
        shield_absorbed: stats.shield_absorbed,
        reactions: stats.reactions,
        max_single_hit: stats.max_single_hit,
        cards_played: stats.cards_played,
        summons_created: stats.summons_created,
        bursts_used: stats.bursts_used,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_ecs::prelude::{HandlerCtx, SignalQueue, spawn_player};
    use open_shen_feature_gcg::model::{BusinessType, GcgDuelLink};
    use open_shen_proto::game::{GCGHeartBeatNotify, GCGOperationReq};
    use open_shen_transport::proto::GcgOperationAnswer;
    use open_shen_types::{ClientSeq, DungeonId, PointId};

    use super::*;

    fn plan() -> DuelPlan {
        DuelPlan {
            business: BusinessType::BossChallenge,
            game_id: GameId(30101),
            deck: GcgDeck {
                characters: vec![GcgCardId(1101), GcgCardId(1102)],
                cards: vec![GcgCardId(311101), GcgCardId(311102)],
                card_back: 7,
                field: 8,
                card_faces: BTreeMap::from([(GcgCardId(1101), 1)]),
            },
            fixed_deck: true,
            custom_params: vec![5],
            dungeon_id: DungeonId(2162),
            point_id: PointId(0),
            forbid_finish_challenges: vec![ChallengeId(13)],
            pve: None,
            opponent: None,
            ai_hp_bonus: 4,
            challenges: vec![GcgChallengeRow {
                id: 15,
                challenge_type: "GCG_CHALLENGE_ROUND_NUM".into(),
                progress: 5,
                ..GcgChallengeRow::default()
            }],
        }
    }

    #[test]
    fn a_create_request_seats_the_player_with_the_plans_deck_and_business_number() {
        let intent = CreateDuel {
            uid: Uid(100),
            plan: plan(),
            player: DuelProfile {
                nickname: "Traveler".into(),
                head_avatar_id: 10000007,
                head_costume_id: 3,
            },
            give_up: None,
        };

        let request = create_request(&intent);

        assert_eq!(request.business_type, 7);
        assert_eq!(request.game_id, 30101);
        assert_eq!(request.custom_params, [5]);
        assert_eq!(request.ai_deck, 0);
        assert_eq!(request.ai_hp_bonus, 4);
        let [seat] = request.players.as_slice() else {
            panic!("one seat expected, got {}", request.players.len());
        };
        assert_eq!((seat.uid, seat.game), (100, 0));
        assert_eq!(seat.nickname, "Traveler");
        assert_eq!((seat.head_avatar_id, seat.head_costume_id), (10000007, 3));
        assert_eq!(seat.characters, [1101, 1102]);
        assert_eq!(seat.cards, [311101, 311102]);
        assert_eq!(seat.card_faces.get(&1101), Some(&1));
        assert_eq!(seat.card_faces.len(), 1);
        assert_eq!((seat.card_back_id, seat.field_id), (7, 8));
        assert!(seat.fixed_deck);
        assert_eq!(seat.forbid_finish_challenges, [13]);
        let shown = GcgDuelChallenge {
            id: 15,
            challenge_type: "GCG_CHALLENGE_ROUND_NUM".into(),
            progress: 5,
            ..GcgDuelChallenge::default()
        };
        assert_eq!(seat.challenges, [shown]);
        assert_eq!(request.ai_seat, None);
    }

    #[test]
    fn a_pick_duel_s_create_seats_the_drafted_opponent_as_a_fixed_ai_deck() {
        let opponent = GcgDeck {
            characters: vec![GcgCardId(1201), GcgCardId(1202)],
            cards: vec![GcgCardId(312101)],
            ..GcgDeck::default()
        };
        let intent = CreateDuel {
            uid: Uid(100),
            plan: DuelPlan {
                opponent: Some(opponent),
                ai_hp_bonus: 0,
                challenges: Vec::new(),
                ..plan()
            },
            player: DuelProfile::default(),
            give_up: None,
        };

        let request = create_request(&intent);

        let ai = request.ai_seat.unwrap();
        assert_eq!(ai.uid, 0);
        assert_eq!(ai.characters, [1201, 1202]);
        assert_eq!(ai.cards, [312101]);
        assert!(ai.fixed_deck);
    }

    #[test]
    fn an_invite_create_seats_the_host_then_the_guest_as_pvp() {
        let seat = |nickname: &str, character| MatchSeat {
            deck: GcgDeck {
                characters: vec![GcgCardId(character)],
                cards: vec![GcgCardId(311101)],
                ..GcgDeck::default()
            },
            player: DuelProfile {
                nickname: nickname.into(),
                ..DuelProfile::default()
            },
            game_id: GameId(0),
        };
        let intent = CreateInviteDuel {
            host: Uid(100),
            guest: Uid(200),
            game_id: GameId(10),
            host_seat: seat("Host", 1101),
            guest_seat: seat("Guest", 1201),
            give_ups: Vec::new(),
        };

        let request = invite_request(&intent);

        let pvp = u32::try_from(BusinessType::Pvp.wire().0).unwrap();
        assert_eq!(request.business_type, pvp);
        assert_eq!(request.game_id, 10);
        assert_eq!(request.ai_deck, 0);
        let seats: Vec<_> = request
            .players
            .iter()
            .map(|seat| {
                (
                    seat.uid,
                    seat.game,
                    seat.nickname.as_str(),
                    seat.characters.clone(),
                )
            })
            .collect();
        let expected = [(100, 0, "Host", vec![1101]), (200, 0, "Guest", vec![1201])];
        assert_eq!(seats, expected);
        assert!(request.players.iter().all(|seat| !seat.fixed_deck));
    }

    #[test]
    fn a_create_multi_never_answered_reads_as_fail() {
        let refused = created(Err("timed out".into()), plan());

        assert_eq!(refused.retcode, Retcode::FAIL);
        assert_eq!((refused.duel_id, refused.verify_code), (0, 0));
        assert!(refused.brief.is_none());
        assert_eq!(refused.plan, plan());
    }

    #[test]
    fn a_created_reply_carries_its_ids_and_the_brief_inside_multis_notify() {
        let notify = GCGGameBriefDataNotify {
            gcg_brief_data: Some(GCGGameBriefData {
                game_uid: 9,
                game_id: 30101,
                ..GCGGameBriefData::default()
            }),
            is_new_game: true,
            ..GCGGameBriefDataNotify::default()
        };
        let rsp = CreateGcgDuelRsp {
            duel_id: 9,
            verify_code: 4,
            brief: Some(GamePayload::from_packet(&Packet::from(notify))),
            ..CreateGcgDuelRsp::default()
        };

        let answered = created(Ok(rsp), plan());

        assert_eq!(answered.retcode, Retcode::SUCC);
        assert_eq!((answered.duel_id, answered.verify_code), (9, 4));
        let brief = answered.brief.expect("the brief should be taken out");
        assert_eq!((brief.game_uid, brief.game_id), (9, 30101));
    }

    #[test]
    fn an_operation_goes_to_multi_as_its_own_client_request() {
        let request = GCGOperationReq {
            op_seq: 12,
            ..GCGOperationReq::default()
        };
        let intent = ForwardDuelOperation {
            uid: Uid(100),
            duel_id: 9,
            verify_code: 4,
            request: request.clone(),
        };

        let notify = operate_notify(intent, 3);

        assert_eq!(
            (notify.uid, notify.duel_id, notify.verify_code),
            (100, 9, 4)
        );
        assert_eq!(notify.game, 3);
        let payload = notify
            .request
            .expect("the request should ride as a payload");
        let sent = GCGOperationReq::try_from(payload.to_packet().unwrap()).unwrap();
        assert_eq!(sent, request);
    }

    #[test]
    fn pushed_packets_keep_their_order_past_an_undecodable_one_and_carry_the_answer() {
        let beat = |server_seq| {
            let notify = GCGHeartBeatNotify {
                server_seq,
                ..GCGHeartBeatNotify::default()
            };
            GamePayload::from_packet(&Packet::from(notify))
        };
        let unknown = GamePayload {
            kind: u32::MAX,
            ..GamePayload::default()
        };
        let notify = GcgPushNotify {
            uid: 100,
            duel_id: 9,
            packets: vec![beat(1), unknown, beat(2)],
            answer: Some(GcgOperationAnswer {
                op_seq: 12,
                retcode: Retcode::GCG_BACK_DUEL_NO_GAME.0,
                ..GcgOperationAnswer::default()
            }),
            ..GcgPushNotify::default()
        };

        let (uid, packets, answer) = pushed(notify);

        assert_eq!(uid, Uid(100));
        let seqs: Vec<u32> = packets
            .into_iter()
            .map(|packet| GCGHeartBeatNotify::try_from(packet).unwrap().server_seq)
            .collect();
        assert_eq!(seqs, [1, 2]);
        let expected = OpAnswer {
            op_seq: 12,
            retcode: Retcode::GCG_BACK_DUEL_NO_GAME,
        };
        assert_eq!(answer, Some(expected));
    }

    #[test]
    fn a_push_without_an_answer_retires_no_operation() {
        let (_, packets, answer) = pushed(GcgPushNotify::default());
        assert!(packets.is_empty());
        assert_eq!(answer, None);
    }

    fn asked(answer: (Packet, Retcode)) -> (Retcode, Retcode) {
        let (packet, retcode) = answer;
        let rsp = GCGAskDuelRsp::try_from(packet).unwrap();
        (Retcode(rsp.retcode), retcode)
    }

    #[test]
    fn an_ask_multi_has_no_duel_for_answers_no_game_and_one_never_answered_fail() {
        let gone = GcgAskDuelRsp {
            retcode: Retcode::GCG_BACK_DUEL_NO_GAME.0,
            ..GcgAskDuelRsp::default()
        };
        let no_game = Retcode::GCG_BACK_DUEL_NO_GAME;

        assert_eq!(asked(ask_answer(Ok(gone))), (no_game, no_game));
        let unanswered = ask_answer(Err("timed out".into()));
        assert_eq!(asked(unanswered), (Retcode::FAIL, Retcode::FAIL));
        let empty = ask_answer(Ok(GcgAskDuelRsp::default()));
        assert_eq!(asked(empty), (Retcode::FAIL, Retcode::FAIL));
    }

    #[test]
    fn an_answered_ask_forwards_multis_board_as_it_came() {
        let board = GCGAskDuelRsp::default();
        let rsp = GcgAskDuelRsp {
            duel: Some(GamePayload::from_packet(&Packet::from(board.clone()))),
            ..GcgAskDuelRsp::default()
        };

        let (packet, retcode) = ask_answer(Ok(rsp));

        assert_eq!(retcode, Retcode::SUCC);
        assert_eq!(GCGAskDuelRsp::try_from(packet).unwrap(), board);
    }

    const PLAYER: Uid = Uid(100);

    fn playing(duel_id: u32, verify_code: u32) -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<SignalQueue>();
        world.init_resource::<Outbox>();
        let player = spawn_player(&mut world, PLAYER).unwrap();
        let active = GcgActiveDuel {
            duel_id,
            verify_code,
            business: BusinessType::BossChallenge,
            game_id: GameId(30101),
            custom_params: Vec::new(),
        };
        world.entity_mut(player).insert(active);

        (world, player)
    }

    fn back(player: Entity, duel_id: u32, verify_code: u32) -> BackToDuel {
        let ctx = HandlerCtx {
            uid: PLAYER,
            player,
            client_seq: ClientSeq(3),
            sent_ms: None,
        };

        BackToDuel {
            ctx,
            duel_id,
            verify_code,
        }
    }

    /// Each `GCGBackToDuelRsp` sent, with the client seq it answers.
    fn back_answers(world: &mut World) -> Vec<(Retcode, Option<ClientSeq>)> {
        let sent = world.resource_mut::<Outbox>().take();

        sent.into_iter()
            .filter_map(|out| {
                let rsp = GCGBackToDuelRsp::try_from(out.packet).ok()?;
                Some((Retcode(rsp.retcode), out.client_seq))
            })
            .collect()
    }

    fn no_game_ask() -> Result<GcgAskDuelRsp, String> {
        Ok(GcgAskDuelRsp {
            retcode: Retcode::GCG_BACK_DUEL_NO_GAME.0,
            ..GcgAskDuelRsp::default()
        })
    }

    fn duel_of(world: &World, player: Entity) -> Option<(u32, u32)> {
        let active = world.get::<GcgActiveDuel>(player)?;
        Some((active.duel_id, active.verify_code))
    }

    #[test]
    fn a_back_answered_for_the_duel_played_rejoins_its_table() {
        let (mut world, player) = playing(9, 4);

        back_replied(&mut world, back(player, 9, 4), Ok(Retcode::SUCC.0));

        assert!(world.get::<GcgDuelLink>(player).is_some());
        assert!(!world.resource::<SignalQueue>().is_empty());
        let answers = back_answers(&mut world);
        assert_eq!(answers, [(Retcode::SUCC, Some(ClientSeq(3)))]);
    }

    #[test]
    fn a_back_without_a_game_or_an_answer_from_multi_answers_its_retcode() {
        let (mut lost, lost_player) = playing(9, 4);
        let (mut unanswered, unanswered_player) = playing(9, 4);

        let no_game = Ok(Retcode::GCG_BACK_DUEL_NO_GAME.0);
        back_replied(&mut lost, back(lost_player, 9, 4), no_game);
        let timed_out = Err("timed out".to_owned());
        back_replied(&mut unanswered, back(unanswered_player, 9, 4), timed_out);

        let no_game = (Retcode::GCG_BACK_DUEL_NO_GAME, Some(ClientSeq(3)));
        assert_eq!(back_answers(&mut lost), [no_game]);
        assert_eq!(duel_of(&lost, lost_player), None);
        let failed = (Retcode::FAIL, Some(ClientSeq(3)));
        assert_eq!(back_answers(&mut unanswered), [failed]);
        assert!(unanswered.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn a_back_answered_after_its_duel_ended_rejoins_nothing() {
        let (mut world, player) = playing(10, 6);
        world.entity_mut(player).remove::<GcgActiveDuel>();

        back_replied(&mut world, back(player, 9, 4), Ok(Retcode::SUCC.0));

        assert!(world.get::<GcgDuelLink>(player).is_none());
        assert!(world.resource::<SignalQueue>().is_empty());
        let answers = back_answers(&mut world);
        assert_eq!(answers, [(Retcode::SUCC, Some(ClientSeq(3)))]);
    }

    #[test]
    fn a_back_for_another_verify_code_is_stale() {
        let (mut world, player) = playing(9, 5);

        back_replied(&mut world, back(player, 9, 4), Ok(Retcode::SUCC.0));

        assert!(world.get::<GcgDuelLink>(player).is_none());
        assert!(world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn a_no_game_ask_for_the_duel_played_forgets_it_and_leaves_the_table() {
        let (mut world, player) = playing(9, 4);
        let ask = AskDuel {
            uid: PLAYER,
            duel_id: 9,
            verify_code: 4,
        };

        ask_replied(&mut world, ask, no_game_ask());

        assert_eq!(duel_of(&world, player), None);
        assert!(!world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn a_late_no_game_ask_keeps_the_newer_duel_and_its_table() {
        let (mut world, player) = playing(10, 6);
        let ask = AskDuel {
            uid: PLAYER,
            duel_id: 9,
            verify_code: 4,
        };

        ask_replied(&mut world, ask, no_game_ask());

        assert_eq!(duel_of(&world, player), Some((10, 6)));
        assert!(world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn a_no_game_give_up_forgets_only_the_duel_it_was_for() {
        let give_up = GiveUpDuel {
            uid: PLAYER,
            duel_id: 9,
            verify_code: 4,
        };
        let no_game = Ok(Retcode::GCG_BACK_DUEL_NO_GAME.0);

        let (mut newer, player) = playing(10, 6);
        give_up_replied(&mut newer, give_up, no_game.clone());
        assert_eq!(duel_of(&newer, player), Some((10, 6)));

        let (mut same, player) = playing(9, 4);
        give_up_replied(&mut same, give_up, no_game);
        assert_eq!(duel_of(&same, player), None);
    }

    #[test]
    fn a_settle_op_keeps_every_field_and_counter() {
        let stats = GcgDuelStats {
            defeated_characters: 1,
            alive_hp_sum: 2,
            damage_taken: 3,
            healing_received: 4,
            shield_absorbed: 5,
            reactions: 6,
            max_single_hit: 7,
            cards_played: 8,
            summons_created: 9,
            bursts_used: 10,
            ..GcgDuelStats::default()
        };
        let op = GcgSettle {
            duel_id: 9,
            verify_code: 4,
            business_type: 6,
            game_id: 30101,
            is_win: true,
            end_reason: 2,
            rounds: 5,
            custom_params: vec![11],
            stats: Some(stats),
            character_cards: vec![1101, 1102],
            winner_controller: 2,
            forbid_finish_challenges: vec![13],
            defeated_opponent_cards: vec![3201, 3201],
            ..GcgSettle::default()
        };

        let settle = settle_of(&op);

        let expected = Settle {
            duel_id: 9,
            verify_code: 4,
            business_type: 6,
            game_id: GameId(30101),
            is_win: true,
            end_reason: 2,
            rounds: 5,
            custom_params: vec![11],
            stats: DuelStats {
                defeated_characters: 1,
                alive_hp_sum: 2,
                damage_taken: 3,
                healing_received: 4,
                shield_absorbed: 5,
                reactions: 6,
                max_single_hit: 7,
                cards_played: 8,
                summons_created: 9,
                bursts_used: 10,
            },
            character_cards: vec![GcgCardId(1101), GcgCardId(1102)],
            defeated_opponent_cards: vec![GcgCardId(3201), GcgCardId(3201)],
            winner_controller: 2,
            forbid_finish_challenges: vec![ChallengeId(13)],
        };
        assert_eq!(settle, expected);
    }

    #[test]
    fn a_settle_without_stats_counts_nothing() {
        let settle = settle_of(&GcgSettle::default());
        assert_eq!(settle.stats, DuelStats::default());
    }
}
