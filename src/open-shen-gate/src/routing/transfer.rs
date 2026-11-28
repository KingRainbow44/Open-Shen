//! Re-pointing a live session at the game holding its co-op host or home.

use std::time::Duration;

use metrics::counter;
use open_shen_proto::Packet;
use open_shen_proto::game::PlayerLoginReq;
use open_shen_transport::Context;
use open_shen_transport::proto::{
    LoginOutcome, TransferTarget, TunnelSessionTransfer, login_begin_req, transfer_target,
};
use open_shen_transport::tunnel::{OutFrame, SessionId};
use open_shen_types::{ClientSeq, CloseReason, Uid};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::metrics::TRANSFERS;
use crate::routing::login::{begin_login, grant};
use crate::routing::{Grant, Phase, Routing, RoutingDeps, Step, logged_in_uid};
use crate::session::outbound::Outbound;

pub(crate) const TRANSFER_DEADLINE: Duration = Duration::from_secs(30);
pub(crate) const FIRST_RETRY: Duration = Duration::from_millis(250);
pub(crate) const MAX_RETRY: Duration = Duration::from_secs(2);

impl Routing {
    pub(super) fn on_transfer(
        &mut self,
        transfer: TunnelSessionTransfer,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        let target = transfer.target.filter(|target| target.target.is_some());
        let Some(target) = target.filter(|_| self.login.is_some()) else {
            warn!("SessionTransfer without a target or a cached login, closing");
            // The game forgot the session when it sent the transfer: nothing goes back.
            self.phase = Phase::Closed;
            return transfer_failed();
        };
        let handle = out.handle();
        handle.set_game(None);
        let (deps, context) = (self.deps.clone(), self.context.clone());
        let (uid, session) = (logged_in_uid(handle), handle.id);
        let intent = transfer_intent(uid, &target);
        let closing = self.closing.clone();
        self.pending = Some(Box::pin(async move {
            let granted = begin_transfer(&deps, &context, uid, session, intent, &closing).await;
            Step::TransferAnswered(granted)
        }));
        self.phase = Phase::Transferring { target };
        self.deadline = Some(Instant::now() + TRANSFER_DEADLINE);
        None
    }

    pub(super) fn on_transfer_answered(
        &mut self,
        grant: Option<Grant>,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        let Phase::Transferring { target } = &self.phase else {
            return None;
        };
        let target = target.clone();
        match grant {
            Some(grant) => {
                self.open_tunnel(grant, Some(target), out.handle());
                None
            }
            None => transfer_failed(),
        }
    }
}

/// Counted; the official gate closes a transfer that does not land with reason 11 too.
pub(super) fn transfer_failed() -> Option<CloseReason> {
    counter!(TRANSFERS, "outcome" => "transfer_failed").increment(1);
    Some(CloseReason::TransferFailed)
}

/// Back to one's own world goes as a fresh login: node refuses a transfer to oneself.
fn transfer_intent(uid: Uid, target: &TransferTarget) -> login_begin_req::Intent {
    match target.target {
        Some(transfer_target::Target::PlayerUid(host)) if host == uid.0 => {
            login_begin_req::Intent::Fresh(true)
        }
        Some(transfer_target::Target::PlayerUid(host)) => {
            login_begin_req::Intent::TransferToPlayer(host)
        }
        Some(transfer_target::Target::HomeOwnerUid(owner)) => {
            login_begin_req::Intent::TransferToHome(owner)
        }
        None => unreachable!("targets without a member are refused on arrival"),
    }
}

/// The cached login, sent again as the official gate does, aimed only at the gate's target.
pub(super) fn replayed_login(login: &PlayerLoginReq, target: &TransferTarget) -> OutFrame {
    let mut replay = login.clone();
    replay.is_transfer = true;
    replay.target_uid = 0;
    replay.target_home_owner_uid = 0;
    replay.target_home_param = 0;
    match target.target {
        Some(transfer_target::Target::PlayerUid(host)) => replay.target_uid = host,
        Some(transfer_target::Target::HomeOwnerUid(owner)) => replay.target_home_owner_uid = owner,
        None => {}
    }
    OutFrame::encode(&Packet::PlayerLoginReq(Box::new(replay)), ClientSeq::NONE)
}

/// Asks node until it grants or refuses for good; the old game's `Offline` may still be in flight.
async fn begin_transfer(
    deps: &RoutingDeps,
    context: &Context,
    uid: Uid,
    session: SessionId,
    intent: login_begin_req::Intent,
    closing: &CancellationToken,
) -> Option<Grant> {
    let mut retry = FIRST_RETRY;
    loop {
        let Ok(answer) = begin_login(deps, context, uid, session, intent.clone()).await else {
            return None;
        };
        match answer.outcome {
            LoginOutcome::STILL_ONLINE_ELSEWHERE | LoginOutcome::NODE_RECOVERING => {
                debug!("transfer for {uid} answered {:?}, retrying", answer.outcome);
                tokio::select! {
                    () = closing.cancelled() => return None,
                    () = sleep(retry) => {}
                }
                retry = (retry * 2).min(MAX_RETRY);
            }
            outcome => {
                let granted = grant(&answer);
                if granted.is_none() {
                    info!("transfer for {uid} refused: {outcome:?}");
                }
                return granted;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use open_shen_proto::MessageKind;
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::{LoginAbortNotify, LoginBeginReq, LoginBeginRsp};
    use open_shen_transport::tunnel::{OutboundBatch, Tunnel, TunnelEvent, TunnelListener};
    use open_shen_transport::{
        Delivery, InProcessBus, QueueGroup, ServerId, ServiceKind, Subscription,
    };
    use tokio::task::JoinHandle;

    use super::*;
    use crate::routing::testing::{
        GAME, Harness, OTHER_GAME, UID, after_token, answer, broker, deps, game_listener, login,
        next_event,
    };
    use crate::routing::{CachedLogin, Phase, TunnelInput};
    use crate::session::{DriverCmd, SessionInput};

    const HOST: u32 = 20_002;

    type Requests = Arc<Mutex<Vec<LoginBeginReq>>>;

    /// Node granting fresh logins on `GAME` and answering the `n`th transfer with `transfer(n)`.
    async fn node(
        bus: &InProcessBus,
        transfer: impl Fn(usize) -> (LoginOutcome, ServerId) + Send + 'static,
    ) -> (Requests, JoinHandle<()>) {
        let node = broker(bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let requests = Requests::default();
        let seen = requests.clone();
        let route = node.route(&node::LOGIN_BEGIN);
        let task = answer(&node, route, move |request: LoginBeginReq| {
            let mut seen = seen.lock().unwrap();
            let fresh = request.intent == Some(login_begin_req::Intent::Fresh(true));
            seen.push(request);
            let (outcome, game) = if fresh {
                (LoginOutcome::GRANTED, GAME)
            } else {
                let fresh = login_begin_req::Intent::Fresh(true);
                let fresh = seen
                    .iter()
                    .filter(|seen| seen.intent == Some(fresh.clone()));
                transfer(seen.len() - fresh.count())
            };
            LoginBeginRsp {
                outcome,
                game_server_id: game.get(),
                login_epoch: 70 + seen.len() as u64,
                ..LoginBeginRsp::default()
            }
        })
        .await;
        (requests, task)
    }

    fn to_player(uid: u32) -> TunnelSessionTransfer {
        TunnelSessionTransfer {
            target: Some(TransferTarget {
                target: Some(transfer_target::Target::PlayerUid(uid)),
                ..TransferTarget::default()
            }),
            ..TunnelSessionTransfer::default()
        }
    }

    /// A routed session on `GAME`, its game end drained past the open and the login.
    async fn routed(
        bus: &InProcessBus,
        harness: &mut Harness,
        listener: &mut TunnelListener,
    ) -> Tunnel {
        routed_with(bus, harness, listener, login("combo")).await
    }

    async fn routed_with(
        bus: &InProcessBus,
        harness: &mut Harness,
        listener: &mut TunnelListener,
        login: Packet,
    ) -> Tunnel {
        after_token(harness);
        assert_eq!(harness.client(login, ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        let mut game = listener.accept().await.unwrap();
        let _opened = next_event(&mut game).await;
        let _login = next_event(&mut game).await;
        let _ = bus;
        game
    }

    /// The game's own `SessionTransfer`, so it accepts a new open for the session.
    fn game_transfers(game: &Tunnel, session: SessionId, transfer: &TunnelSessionTransfer) {
        let mut batch = OutboundBatch::default();
        batch.session_transfer(session, transfer);
        game.tx.send(batch).unwrap();
    }

    async fn replayed_login(game: &mut Tunnel) -> (ClientSeq, Box<PlayerLoginReq>) {
        let TunnelEvent::Frame {
            kind,
            client_seq,
            body,
            ..
        } = next_event(game).await
        else {
            panic!("expected the replayed login");
        };
        assert_eq!(kind, MessageKind::PlayerLoginReq);
        let Packet::PlayerLoginReq(request) = Packet::decode_base(kind, &body).unwrap() else {
            unreachable!();
        };
        (client_seq, request)
    }

    #[tokio::test]
    async fn transfer_reopens_on_the_target_game_with_the_cached_login() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (requests, _node) = node(&bus, |_| (LoginOutcome::GRANTED, OTHER_GAME)).await;
        let mut first = game_listener(&bus, GAME).await;
        let mut second = game_listener(&bus, OTHER_GAME).await;
        let mut harness = Harness::new(&deps);
        let _old = routed(&bus, &mut harness, &mut first).await;
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(HOST))), None);
        assert_eq!(harness.handle().game(), None);
        assert!(harness.routing.deadline().is_some());
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        let mut target = second.accept().await.unwrap();
        let TunnelEvent::Opened { session, open, .. } = next_event(&mut target).await else {
            panic!("expected Opened on the target game");
        };
        assert_eq!(session, harness.handle().id);
        assert_eq!((open.uid, open.login_epoch), (UID, 72));
        assert_eq!(open.transfer, to_player(HOST).target);
        let (client_seq, replay) = replayed_login(&mut target).await;
        assert_eq!(client_seq, ClientSeq::NONE);
        assert!(replay.is_transfer);
        assert_eq!((replay.target_uid, replay.token.as_str()), (HOST, "combo"));
        assert_eq!(harness.handle().game(), Some(OTHER_GAME));
        assert_eq!(harness.routing.deadline(), None);
        let intent = requests.lock().unwrap()[1].intent.clone();
        assert_eq!(
            intent,
            Some(login_begin_req::Intent::TransferToPlayer(HOST))
        );
    }

    /// The client's login with every transfer field set, as a forged one would have them.
    fn forged_login() -> Packet {
        let Packet::PlayerLoginReq(mut forged) = login("combo") else {
            unreachable!();
        };
        forged.is_transfer = true;
        forged.target_home_owner_uid = 555;
        forged.target_home_param = 9;
        Packet::PlayerLoginReq(forged)
    }

    /// Transfers a session routed on `GAME` with a forged login to `transfer`, on `GAME` again.
    async fn replay_for(transfer: TunnelSessionTransfer) -> (Box<PlayerLoginReq>, Requests) {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (requests, _node) = node(&bus, |_| (LoginOutcome::GRANTED, GAME)).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let mut game = routed_with(&bus, &mut harness, &mut listener, forged_login()).await;
        game_transfers(&game, harness.handle().id, &transfer);
        assert_eq!(harness.tunnel(TunnelInput::Transfer(transfer)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        assert!(matches!(
            next_event(&mut game).await,
            TunnelEvent::Opened { .. }
        ));
        let (_, replay) = replayed_login(&mut game).await;
        (replay, requests)
    }

    #[tokio::test]
    async fn replayed_login_carries_is_transfer_and_the_target() {
        let (replay, _) = replay_for(to_player(HOST)).await;
        assert!(replay.is_transfer);
        let targets = (
            replay.target_uid,
            replay.target_home_owner_uid,
            replay.target_home_param,
        );
        assert_eq!(targets, (HOST, 0, 0));
    }

    #[tokio::test]
    async fn a_home_transfer_replays_the_login_with_only_the_owner() {
        let home = TunnelSessionTransfer {
            target: Some(TransferTarget {
                target: Some(transfer_target::Target::HomeOwnerUid(HOST)),
                ..TransferTarget::default()
            }),
            ..TunnelSessionTransfer::default()
        };
        let (replay, requests) = replay_for(home).await;
        assert!(replay.is_transfer);
        let targets = (
            replay.target_uid,
            replay.target_home_owner_uid,
            replay.target_home_param,
        );
        assert_eq!(targets, (0, HOST, 0));
        let intent = requests.lock().unwrap()[1].intent.clone();
        assert_eq!(intent, Some(login_begin_req::Intent::TransferToHome(HOST)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_transfer_without_a_target_tells_the_game_nothing() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, |_| (LoginOutcome::GRANTED, GAME)).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let mut game = routed(&bus, &mut harness, &mut listener).await;
        let transfer = TunnelSessionTransfer::default();
        assert_eq!(
            harness.tunnel(TunnelInput::Transfer(transfer)),
            Some(CloseReason::TransferFailed)
        );
        let handle = harness.core.handle.clone();
        harness
            .routing
            .on_closed(&handle, CloseReason::TransferFailed)
            .await;
        let told = tokio::time::timeout(Duration::from_secs(1), game.rx.recv()).await;
        assert!(told.is_err(), "the game was told {told:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn transfer_to_the_same_game_reuses_its_tunnel() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, |_| (LoginOutcome::GRANTED, GAME)).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let mut game = routed(&bus, &mut harness, &mut listener).await;
        game_transfers(&game, harness.handle().id, &to_player(HOST));
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(HOST))), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        assert!(matches!(
            next_event(&mut game).await,
            TunnelEvent::Opened { .. }
        ));
        let (_, replay) = replayed_login(&mut game).await;
        assert!(replay.is_transfer);
        let another = tokio::time::timeout(Duration::from_secs(1), listener.accept()).await;
        assert!(
            another.is_err(),
            "a second tunnel was opened to the same game"
        );
    }

    #[tokio::test]
    async fn transfer_to_the_own_uid_is_sent_as_a_fresh_login() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (requests, _node) = node(&bus, |_| (LoginOutcome::GRANTED, GAME)).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let _game = routed(&bus, &mut harness, &mut listener).await;
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(UID))), None);
        assert_eq!(harness.step().await, None);
        let intent = requests.lock().unwrap()[1].intent.clone();
        assert_eq!(intent, Some(login_begin_req::Intent::Fresh(true)));
    }

    #[tokio::test(start_paused = true)]
    async fn still_online_elsewhere_is_retried_until_granted() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (requests, _node) = node(&bus, |attempt| match attempt {
            1 => (LoginOutcome::STILL_ONLINE_ELSEWHERE, GAME),
            2 => (LoginOutcome::NODE_RECOVERING, GAME),
            _ => (LoginOutcome::GRANTED, GAME),
        })
        .await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        harness.routing.login = Some(CachedLogin {
            request: Box::default(),
            client_seq: ClientSeq(3),
        });
        let _listener = game_listener(&bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        harness.routing.phase = Phase::Routed { tunnel };
        let started = tokio::time::Instant::now();
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(HOST))), None);
        assert_eq!(harness.step().await, None);
        assert!(matches!(harness.routing.phase, Phase::Opening { .. }));
        assert_eq!(requests.lock().unwrap().len(), 3);
        assert!(started.elapsed() >= FIRST_RETRY * 3);
    }

    async fn login_aborts(bus: &InProcessBus) -> Subscription<LoginAbortNotify> {
        let node = broker(bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let route = node.topic(&node::LOGIN_ABORT);
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        node.subscribe(&route, delivery).await.unwrap()
    }

    #[tokio::test]
    async fn a_client_leaving_mid_transfer_aborts_the_grant_node_returns() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, |_| (LoginOutcome::GRANTED, OTHER_GAME)).await;
        let mut aborts = login_aborts(&bus).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let _game = routed(&bus, &mut harness, &mut listener).await;
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(HOST))), None);

        let handle = harness.core.handle.clone();
        harness
            .routing
            .on_closed(&handle, CloseReason::ClientClose)
            .await;

        let wait = Duration::from_secs(5);
        let abort = tokio::time::timeout(wait, aborts.next()).await.unwrap();
        let abort = abort.unwrap().message;
        assert_eq!((abort.uid, abort.login_epoch), (UID, 72));
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_leaving_between_transfer_retries_asks_node_no_more() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let still_online = |_| (LoginOutcome::STILL_ONLINE_ELSEWHERE, GAME);
        let (requests, _node) = node(&bus, still_online).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let _game = routed(&bus, &mut harness, &mut listener).await;
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(HOST))), None);
        let asking = tokio::time::timeout(FIRST_RETRY / 2, harness.routing.next_step()).await;
        assert!(asking.is_err());
        let asked = requests.lock().unwrap().len();

        let handle = harness.core.handle.clone();
        let closed = harness
            .routing
            .on_closed(&handle, CloseReason::ClientClose);

        tokio::time::timeout(TRANSFER_DEADLINE, closed).await.unwrap();
        assert_eq!(requests.lock().unwrap().len(), asked);
    }

    #[tokio::test]
    async fn target_offline_closes_with_transfer_failed() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, |_| (LoginOutcome::TARGET_OFFLINE, GAME)).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let _game = routed(&bus, &mut harness, &mut listener).await;
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(HOST))), None);
        assert_eq!(harness.step().await, Some(CloseReason::TransferFailed));
    }

    #[tokio::test(start_paused = true)]
    async fn transfer_deadline_closes_with_transfer_failed() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let still_online = |_| (LoginOutcome::STILL_ONLINE_ELSEWHERE, GAME);
        let (requests, _node) = node(&bus, still_online).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let _game = routed(&bus, &mut harness, &mut listener).await;
        let (inbox, mut commands, task) = harness.spawn();
        let started = tokio::time::Instant::now();
        let transfer = TunnelInput::Transfer(to_player(HOST));
        inbox.send(SessionInput::Tunnel(transfer)).await.unwrap();
        task.await.unwrap();
        assert!(started.elapsed() >= TRANSFER_DEADLINE);
        assert!(requests.lock().unwrap().len() > 2);
        let Ok(DriverCmd::Close { reason, .. }) = commands.try_recv() else {
            panic!("no close at the transfer deadline");
        };
        assert_eq!(reason, CloseReason::TransferFailed);
    }

    /// Sends `packet` while a transfer is asked of node, then lets it land on the same game.
    async fn sent_during_a_transfer(packet: impl Fn() -> Packet) {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, |_| (LoginOutcome::GRANTED, GAME)).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        let mut game = routed(&bus, &mut harness, &mut listener).await;
        game_transfers(&game, harness.handle().id, &to_player(HOST));
        assert_eq!(harness.tunnel(TunnelInput::Transfer(to_player(HOST))), None);
        assert_eq!(harness.client(packet(), ClientSeq(8)), None);
        assert!(harness.sent().await.is_empty());
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.client(packet(), ClientSeq(9)), None);
        assert_eq!(harness.step().await, None);
        assert!(matches!(
            next_event(&mut game).await,
            TunnelEvent::Opened { .. }
        ));
        let (client_seq, _) = replayed_login(&mut game).await;
        assert_eq!(client_seq, ClientSeq::NONE);
        let more = tokio::time::timeout(Duration::from_secs(1), game.rx.recv()).await;
        assert!(
            more.is_err(),
            "a client packet sent during the transfer reached a game"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn client_packets_during_transfer_are_dropped() {
        sent_during_a_transfer(|| Packet::PlayerSetPauseReq(Box::default())).await;
    }

    #[tokio::test(start_paused = true)]
    async fn pings_during_transfer_are_dropped() {
        sent_during_a_transfer(|| Packet::PingReq(Box::default())).await;
    }
}
