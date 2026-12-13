//! `[game] echo`: a stub game that logs players in and echoes their packets back.

use std::collections::HashMap;
use std::time::Duration;

use bytes::Bytes;
use open_shen_proto::game::{
    EnterSceneDoneRsp, EnterSceneReadyRsp, EnterType, PingReq, PingRsp, PlayerEnterSceneNotify,
    PlayerLoginRsp, PostEnterSceneRsp, SceneInitFinishRsp, SceneTeamAvatar, SceneTeamUpdateNotify,
    Vector,
};
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{
    CommitOutcome, Endpoint, LoginCommitReq, PlayerPresence, TunnelSessionOpen,
};
use open_shen_transport::tunnel::{
    CloseReason, OutFrame, OutboundBatch, SessionId, Tunnel, TunnelEvent, TunnelIdentity,
    TunnelListener, TunnelTx,
};
use open_shen_transport::{Broker, Context, Presence, Scope};
use open_shen_types::{ClientSeq, EntityCategory, EntityId, Uid};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::login::LoginEpoch;
use crate::login::node::{TUNNEL_ENDPOINT, publish, status};
use crate::{GameConfig, GameError};

const ENTER_TOKEN: u32 = 1;
const BIG_WORLD_SCENE: u32 = 3;
const COMMIT_TIMEOUT: Duration = Duration::from_secs(5);

/// Refuses to start the stub unless the operator opted in, then warns loudly.
pub(crate) fn confirm(accepted: bool) -> Result<(), GameError> {
    if !accepted {
        return Err(GameError::EchoUnconfirmed);
    }

    warn!("ECHO STUB: this game takes real logins into a fake world with no saves");
    Ok(())
}

/// Registers with node and serves the gates' tunnels until `shutdown`, without worlds or saves.
pub(crate) async fn serve(
    config: GameConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), GameError> {
    let Scope::Region(region) = broker.scope().clone() else {
        unreachable!("the game is a regional server");
    };

    let identity = TunnelIdentity::generate()?;
    let mut listener =
        TunnelListener::start(&broker, &config.game.tunnel, identity, shutdown.clone()).await?;
    info!("echo game serving tunnels at {}", listener.endpoint());

    let endpoint = Endpoint {
        name: TUNNEL_ENDPOINT.to_owned(),
        address: listener.endpoint().to_string(),
        ..Endpoint::default()
    };
    let (_load, load) = watch::channel(Default::default());
    let (presence, _) = Presence::start(
        broker.clone(),
        region,
        vec![endpoint],
        Vec::new(),
        load,
        config.heartbeat_interval,
    );
    let ping = broker.serve_ping(shutdown.child_token()).await?;

    let mut readers = JoinSet::new();
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            tunnel = listener.accept() => match tunnel {
                Some(tunnel) => {
                    readers.spawn(echo_tunnel(tunnel, broker.clone(), shutdown.clone()));
                }
                None => break,
            },
            Some(_) = readers.join_next() => {}
        }
    }

    listener.drain();
    presence.stop().await;
    readers.join_all().await;
    if let Err(error) = ping.await {
        warn!("echo game ping task failed: {error}");
    }

    Ok(())
}

/// Answers one gate's sessions until the tunnel ends.
async fn echo_tunnel(tunnel: Tunnel, broker: Broker, stop: CancellationToken) {
    let Tunnel { tx, mut rx, .. } = tunnel;
    let mut players: HashMap<SessionId, (Uid, LoginEpoch)> = HashMap::new();
    let mut calls = JoinSet::new();

    let mut closing = false;
    loop {
        tokio::select! {
            // Dropping `rx` would cut the writer off mid-queue, so keep reading until `Lost`.
            () = stop.cancelled(), if !closing => {
                tx.close();
                closing = true;
            }
            Some(_) = calls.join_next() => {}
            event = rx.recv() => match event {
                Some(TunnelEvent::Opened { session, open, .. }) => match player(&open) {
                    Some(player) => {
                        players.insert(session, player);
                    }
                    None => close(&tx, session),
                },
                Some(TunnelEvent::Frame { session, kind, client_seq, body, .. }) => {
                    let Some(&(uid, epoch)) = players.get(&session) else {
                        continue;
                    };

                    let frames = answer(uid, kind, client_seq, body);
                    if kind == MessageKind::PlayerLoginReq {
                        let (broker, tx) = (broker.clone(), tx.clone());
                        calls.spawn(commit_then_send(broker, tx, session, uid, epoch, frames));
                    } else {
                        send(&tx, session, &frames);
                    }
                }
                Some(TunnelEvent::Closed { session, .. }) => {
                    if let Some((uid, epoch)) = players.remove(&session) {
                        calls.spawn(went_offline(broker.clone(), uid, epoch));
                    }
                }
                Some(TunnelEvent::Lost(_)) => {
                    for (_, (uid, epoch)) in players.drain() {
                        calls.spawn(went_offline(broker.clone(), uid, epoch));
                    }
                }
                Some(_) => {}
                None => break,
            },
        }
    }

    calls.join_all().await;
}

fn player(open: &TunnelSessionOpen) -> Option<(Uid, LoginEpoch)> {
    let epoch = LoginEpoch::new(open.login_epoch)?;
    (open.uid != 0).then_some((Uid(open.uid), epoch))
}

/// Commits the login at node as a real game does, so node's online table stays true.
async fn commit_then_send(
    broker: Broker,
    tx: TunnelTx,
    session: SessionId,
    uid: Uid,
    epoch: LoginEpoch,
    frames: Vec<OutFrame>,
) {
    let request = LoginCommitReq {
        uid: uid.0,
        login_epoch: epoch.get(),
        ..LoginCommitReq::default()
    };
    let route = broker.route(&node::LOGIN_COMMIT);
    let context = Context::for_player(uid);

    match broker
        .request_with_timeout(&route, &request, &context, COMMIT_TIMEOUT)
        .await
    {
        Ok(rsp) if rsp.outcome == CommitOutcome::COMMITTED => send(&tx, session, &frames),
        Ok(rsp) => {
            debug!(
                "login of {} superseded by epoch {}",
                uid.0, rsp.current_epoch
            );
            close(&tx, session);
        }
        Err(error) => {
            warn!("login commit of {} failed: {error}", uid.0);
            close(&tx, session);
        }
    }
}

async fn went_offline(broker: Broker, uid: Uid, epoch: LoginEpoch) {
    let offline = status(uid, PlayerPresence::OFFLINE, epoch, None);
    publish(&broker, offline, &Context::for_player(uid)).await;
}

fn send(tx: &TunnelTx, session: SessionId, frames: &[OutFrame]) {
    let mut batch = OutboundBatch::default();
    batch.frames(session, frames);
    if let Err(error) = tx.send(batch) {
        debug!("echo to session {} not sent: {error}", session.get());
    }
}

fn close(tx: &TunnelTx, session: SessionId) {
    let mut batch = OutboundBatch::default();
    batch.session_close(session, CloseReason::ServerKick);
    if let Err(error) = tx.send(batch) {
        debug!("closing session {} failed: {error}", session.get());
    }
}

/// The frames sent back for one client packet.
///
/// Login and scene entry steps are answered, every other packet goes back as it came.
pub(crate) fn answer(uid: Uid, kind: MessageKind, seq: ClientSeq, body: Bytes) -> Vec<OutFrame> {
    let reply = |packet: Packet| OutFrame::encode(&packet, seq);
    let notify = |packet: Packet| OutFrame::encode(&packet, ClientSeq::NONE);
    let token = ENTER_TOKEN;

    match kind {
        MessageKind::PlayerLoginReq => vec![
            notify(enter_scene(uid).into()),
            reply(PlayerLoginRsp::default().into()),
        ],
        MessageKind::EnterSceneReadyReq => vec![reply(
            EnterSceneReadyRsp { enter_scene_token: token, ..Default::default() }.into(),
        )],
        MessageKind::SceneInitFinishReq => vec![
            notify(team(uid).into()),
            reply(SceneInitFinishRsp { enter_scene_token: token, ..Default::default() }.into()),
        ],
        MessageKind::EnterSceneDoneReq => vec![reply(
            EnterSceneDoneRsp { enter_scene_token: token, ..Default::default() }.into(),
        )],
        MessageKind::PostEnterSceneReq => vec![reply(
            PostEnterSceneRsp { enter_scene_token: token, ..Default::default() }.into(),
        )],
        MessageKind::PingReq => pong(kind, &body).map(reply).into_iter().collect(),
        _ => vec![OutFrame {
            kind,
            client_seq: seq,
            body,
            sent_ms: None,
            rtt_ms: None,
        }],
    }
}

fn enter_scene(uid: Uid) -> PlayerEnterSceneNotify {
    let pos = Vector {
        x: 2747.6,
        y: 194.6,
        z: -1719.4,
        ..Vector::default()
    };

    PlayerEnterSceneNotify {
        scene_id: BIG_WORLD_SCENE,
        pos: Some(pos),
        r#type: EnterType::ENTER_SELF,
        target_uid: uid.0,
        enter_scene_token: ENTER_TOKEN,
        is_first_login_enter_scene: true,
        ..PlayerEnterSceneNotify::default()
    }
}

fn team(uid: Uid) -> SceneTeamUpdateNotify {
    let entity = EntityId::new(EntityCategory::Avatar, 1).expect("index 1 fits any layout");
    let avatar = SceneTeamAvatar {
        player_uid: uid.0,
        scene_id: BIG_WORLD_SCENE,
        entity_id: entity.raw(),
        is_player_cur_avatar: true,
        is_on_scene: true,
        ..SceneTeamAvatar::default()
    };

    SceneTeamUpdateNotify {
        scene_team_avatar_list: vec![avatar],
        ..SceneTeamUpdateNotify::default()
    }
}

fn pong(kind: MessageKind, body: &[u8]) -> Option<Packet> {
    let req = PingReq::try_from(Packet::decode_base(kind, body).ok()?).ok()?;
    let rsp = PingRsp {
        seq: req.seq,
        client_time: req.client_time,
        ..PingRsp::default()
    };

    Some(rsp.into())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::{PingReq, PlayerLoginReq, SceneInitFinishReq, UnionCmdNotify};

    use super::*;

    const UID: Uid = Uid(10001);

    #[test]
    fn the_stub_refuses_to_start_without_the_opt_in() {
        assert!(matches!(confirm(false), Err(GameError::EchoUnconfirmed)));
        assert!(confirm(true).is_ok());
    }

    /// The answers to `packet` sent at `seq`, and the seq each answer carries.
    fn ask(packet: Packet, seq: u32) -> (Vec<Packet>, Vec<u32>) {
        let frame = OutFrame::encode(&packet, ClientSeq(seq));
        let frames = answer(UID, frame.kind, frame.client_seq, frame.body);

        let seqs = frames.iter().map(|frame| frame.client_seq.0).collect();
        let packets = frames
            .into_iter()
            .map(|frame| Packet::decode_base(frame.kind, &frame.body).unwrap())
            .collect();

        (packets, seqs)
    }

    #[test]
    fn a_login_enters_the_scene_then_answers_success() {
        let (packets, seqs) = ask(PlayerLoginReq::default().into(), 3);

        let [
            Packet::PlayerEnterSceneNotify(enter),
            Packet::PlayerLoginRsp(rsp),
        ] = &packets[..]
        else {
            panic!("expected the scene entry then the login response, got {packets:?}");
        };
        assert_eq!(enter.target_uid, UID.0);
        assert_eq!(enter.enter_scene_token, ENTER_TOKEN);
        assert!(enter.pos.is_some());
        assert_eq!(rsp.retcode, 0);
        assert_eq!(seqs, [0, 3]);
    }

    #[test]
    fn scene_init_sends_the_players_current_avatar_before_its_response() {
        let (packets, seqs) = ask(SceneInitFinishReq::default().into(), 5);

        let [
            Packet::SceneTeamUpdateNotify(team),
            Packet::SceneInitFinishRsp(rsp),
        ] = &packets[..]
        else {
            panic!("expected the team then the init response, got {packets:?}");
        };
        let [avatar] = &team.scene_team_avatar_list[..] else {
            panic!("expected one avatar");
        };
        assert_eq!(avatar.player_uid, UID.0);
        assert!(avatar.is_player_cur_avatar);
        assert_ne!(avatar.entity_id, 0);
        assert_eq!((rsp.retcode, rsp.enter_scene_token), (0, ENTER_TOKEN));
        assert_eq!(seqs, [0, 5]);
    }

    #[test]
    fn a_ping_is_answered_with_its_seq_and_client_time() {
        let ping = PingReq {
            seq: 9,
            client_time: 1_800_000_000,
            ..PingReq::default()
        };

        let (packets, seqs) = ask(ping.into(), 11);

        let [Packet::PingRsp(rsp)] = &packets[..] else {
            panic!("expected one ping response, got {packets:?}");
        };
        assert_eq!(
            (rsp.retcode, rsp.seq, rsp.client_time),
            (0, 9, 1_800_000_000)
        );
        assert_eq!(seqs, [11]);
    }

    #[test]
    fn any_other_packet_is_echoed_byte_for_byte() {
        let union: Packet = UnionCmdNotify::default().into();
        let sent = OutFrame::encode(&union, ClientSeq(12));

        let frames = answer(UID, sent.kind, sent.client_seq, sent.body.clone());

        let [echo] = &frames[..] else {
            panic!("expected one echo");
        };
        assert_eq!((echo.kind, echo.client_seq), (sent.kind, sent.client_seq));
        assert_eq!(echo.body, sent.body);
    }
}
