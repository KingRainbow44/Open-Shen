use std::sync::Arc;
use std::time::Duration;

use open_shen_types::Uid;
use tokio::time::MissedTickBehavior;
use tracing::debug;

use super::service::{MailService, bins, loaded};
use crate::metrics;
use crate::service::Fail;

/// Resends the appends of claims left `Claiming` every `every`, until each settles.
pub(super) async fn run(service: Arc<MailService>, every: Duration) {
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticks.tick().await;
    loop {
        ticks.tick().await;
        settle_stuck(&service).await;
    }
}

pub(super) async fn settle_stuck(service: &MailService) {
    for uid in service.stuck_uids() {
        if let Err(fail) = settle(service, uid).await {
            debug!("stuck mail claim of uid {} stays: {}", uid.0, fail.reason);
        }
    }
    metrics::claims_waiting(service.stuck_uids().len());
}

/// One try per round; a uid leaves the set once its stored mailbox holds no `Claiming` mail.
async fn settle(service: &MailService, uid: Uid) -> Result<(), Fail> {
    let mut guard = service.lock(uid).await?;
    let mut mailbox = loaded(&guard).clone();
    let claims = mailbox.pending_claims();
    let settled = service.settle_claims(uid, &mut mailbox, claims, 1).await;
    let claiming = mailbox.is_claiming();
    service.save_if_changed(uid, &mut guard, mailbox).await?;
    if !claiming {
        service.unstick(uid);
        metrics::claim_settled();
    }

    let mut changed = settled.confirmed;
    changed.extend(settled.unclaimed);
    let mails = bins(loaded(&guard), &changed);
    drop(guard);
    service.push(uid, mails).await;
    if let Some((seq, _)) = settled.newest {
        service.push_offline_op(uid, seq).await;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_common::proto::MailAttachmentState;
    use open_shen_transport::catalogue::{game, node};
    use open_shen_transport::proto::{
        ClaimMailsReq, LocatePlayersRsp, PlayerLocation, PlayerPresence, SendMailReq,
    };
    use open_shen_transport::{Delivery, QueueGroup, ServerId, ServiceKind};

    use super::*;
    use crate::mail::fake::{Fixture, broker, item_body};

    /// Node reports every uid online on game 4.
    async fn online_on_game_four(fixture: &Fixture) {
        let node = broker(&fixture.bus, ServiceKind::Node, 1);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let mut locate = node
            .serve(&node.route(&node::PLAYER_LOCATE), group)
            .await
            .unwrap();
        tokio::spawn(async move {
            while let Some(request) = locate.next().await {
                let players = request
                    .message
                    .uids
                    .iter()
                    .map(|&uid| PlayerLocation {
                        uid,
                        presence: PlayerPresence::ONLINE,
                        game_id: 4,
                        ..PlayerLocation::default()
                    })
                    .collect();
                let reply = LocatePlayersRsp {
                    players,
                    ..LocatePlayersRsp::default()
                };
                request.reply(&reply).await.unwrap();
            }
        });
    }

    async fn stuck_claim(fixture: &Fixture) {
        let send = SendMailReq {
            to_uid: 7,
            mail: Some(item_body(201, 2)),
            ..SendMailReq::default()
        };
        fixture.service.send(send, fixture.game()).await.unwrap();
        fixture.db().drop_appends = 3;
        let claim = ClaimMailsReq {
            uid: 7,
            mail_ids: vec![1],
            ..ClaimMailsReq::default()
        };
        assert!(fixture.service.claim(claim).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn the_retry_task_settles_a_stuck_claim_without_a_player_request() {
        let fixture = Fixture::new().await;
        online_on_game_four(&fixture).await;
        let game = broker(&fixture.bus, ServiceKind::Game, 4);
        let route = game.topic_to(&game::PUSH_MAIL, ServerId::new(4).unwrap());
        let mut inbox = game.subscribe(&route, Delivery::Fanout).await.unwrap();
        let route = game.topic_to(&game::PUSH_OFFLINE_OP, ServerId::new(4).unwrap());
        let mut ops = game.subscribe(&route, Delivery::Fanout).await.unwrap();
        stuck_claim(&fixture).await;
        let _sent = inbox.next().await.unwrap();

        let every = Duration::from_secs(30);
        let task = tokio::spawn(run(Arc::clone(&fixture.service), every));
        tokio::time::sleep(every + Duration::from_secs(1)).await;

        let stored = fixture.stored_mailbox(7);
        assert_eq!(stored.mails[0].attachment, MailAttachmentState::CLAIMED);
        assert!(fixture.service.stuck_uids().is_empty());
        assert_eq!(fixture.db().queued.len(), 1);
        let pushed = inbox.next().await.unwrap().message;
        assert_eq!(pushed.mails[0].attachment, MailAttachmentState::CLAIMED);
        let op = tokio::time::timeout(Duration::from_secs(5), ops.next());
        let op = op
            .await
            .expect("the grant's seq is pushed")
            .unwrap()
            .message;
        assert_eq!((op.uid, op.seq), (7, 1));
        task.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_mailbox_loaded_with_a_claiming_mail_joins_the_retry_set() {
        let fixture = Fixture::new().await;
        stuck_claim(&fixture).await;
        let restarted = Fixture {
            service: Arc::new(super::super::service::MailService::new(
                fixture.service.broker().clone(),
                &crate::config::MultiConfig::default(),
                super::super::mailbox::MailCaps::OFFICIAL,
                open_shen_transport::ClockOffset::default(),
            )),
            ..fixture
        };
        assert!(restarted.service.stuck_uids().is_empty());

        let list = open_shen_transport::proto::GetMailsReq {
            uid: 7,
            ..Default::default()
        };
        restarted.service.list(list).await.unwrap();
        assert_eq!(restarted.service.stuck_uids(), [Uid(7)]);
        settle_stuck(&restarted.service).await;
        assert!(restarted.service.stuck_uids().is_empty());
        let stored = restarted.stored_mailbox(7);
        assert_eq!(stored.mails[0].attachment, MailAttachmentState::CLAIMED);
    }
}
