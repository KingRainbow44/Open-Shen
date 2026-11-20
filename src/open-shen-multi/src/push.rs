use std::collections::HashMap;

use open_shen_protobuf::Message;
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{LocatePlayersReq, PlayerPresence};
use open_shen_transport::{Broker, BrokerError, Context, InstanceTopic, ServerId};
use open_shen_types::{Retcode, Uid};
use tracing::warn;

use crate::metrics;
use crate::service::MultiService;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pushed {
    Delivered(ServerId),
    Offline,
}

/// Publishes to the game a player is online on; no locate cache, so a transfer never misdelivers.
#[derive(Clone)]
pub struct Pusher {
    broker: Broker,
    service: MultiService,
}

impl Pusher {
    /// `service` labels the push metrics.
    pub fn new(broker: Broker, service: MultiService) -> Self {
        Self { broker, service }
    }

    /// One `R.node.player.locate` for every uid; `SaveWait` and `Pending` count as offline.
    pub async fn locate(&self, uids: &[Uid]) -> Result<HashMap<Uid, ServerId>, BrokerError> {
        Ok(self.located(uids).await?.unwrap_or_default())
    }

    /// `None` when node refused the locate.
    async fn located(&self, uids: &[Uid]) -> Result<Option<HashMap<Uid, ServerId>>, BrokerError> {
        let request = LocatePlayersReq {
            uids: uids.iter().map(|uid| uid.0).collect(),
            ..LocatePlayersReq::default()
        };
        let route = self.broker.route(&node::PLAYER_LOCATE);
        let reply = self
            .broker
            .request(&route, &request, &Context::default())
            .await?;
        if Retcode(reply.retcode) != Retcode::SUCC {
            warn!(
                "node answered locate with retcode {}; pushing to nobody",
                reply.retcode
            );
            return Ok(None);
        }

        let mut online = HashMap::new();
        for player in reply.players {
            let game = ServerId::new(player.game_id);
            if let (PlayerPresence::ONLINE, Some(game)) = (player.presence, game) {
                online.insert(Uid(player.uid), game);
            }
        }

        Ok(Some(online))
    }

    pub async fn push<M: Message>(
        &self,
        topic: &InstanceTopic<M>,
        uid: Uid,
        message: &M,
    ) -> Result<Pushed, BrokerError> {
        let pushed = self.locate_and_publish(topic, uid, message).await;
        match pushed {
            Ok(Pushed::Delivered(_)) => metrics::push_delivered(self.service),
            Ok(Pushed::Offline) => {}
            Err(_) => metrics::push_dropped(self.service),
        }
        pushed
    }

    async fn locate_and_publish<M: Message>(
        &self,
        topic: &InstanceTopic<M>,
        uid: Uid,
        message: &M,
    ) -> Result<Pushed, BrokerError> {
        let Some(online) = self.located(&[uid]).await? else {
            metrics::push_dropped(self.service);
            return Ok(Pushed::Offline);
        };
        let Some(&game) = online.get(&uid) else {
            return Ok(Pushed::Offline);
        };

        let route = self.broker.topic_to(topic, game);
        self.broker
            .publish(&route, message, &Context::default())
            .await?;

        Ok(Pushed::Delivered(game))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_transport::catalogue::game;
    use open_shen_transport::proto::{LocatePlayersRsp, OfflineOpNotify, PlayerLocation};
    use open_shen_transport::{
        BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, Scope, ServiceKind,
        Subscription,
    };
    use tokio::task::JoinSet;

    use super::*;

    fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    fn located(uid: u32, presence: PlayerPresence, game_id: u32) -> PlayerLocation {
        PlayerLocation {
            uid,
            presence,
            game_id,
            ..PlayerLocation::default()
        }
    }

    /// Node knows uid 1 online on game 4, 2 saving on game 4 and 3 pending on game 5.
    async fn fake_node(bus: &InProcessBus, tasks: &mut JoinSet<()>) {
        let node = broker(bus, ServiceKind::Node, 1);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let route = node.route(&node::PLAYER_LOCATE);
        let mut locate = node.serve(&route, group).await.unwrap();
        let known = [
            located(1, PlayerPresence::ONLINE, 4),
            located(2, PlayerPresence::SAVE_WAIT, 4),
            located(3, PlayerPresence::PENDING, 5),
        ];
        tasks.spawn(async move {
            while let Some(request) = locate.next().await {
                let players = known
                    .iter()
                    .filter(|player| request.message.uids.contains(&player.uid))
                    .cloned()
                    .collect();
                let reply = LocatePlayersRsp {
                    players,
                    ..LocatePlayersRsp::default()
                };
                request.reply(&reply).await.unwrap();
            }
        });
    }

    async fn game_inbox(bus: &InProcessBus, id: u32) -> Subscription<OfflineOpNotify> {
        let game = broker(bus, ServiceKind::Game, id);
        let route = game.topic_to(&game::PUSH_OFFLINE_OP, ServerId::new(id).unwrap());
        game.subscribe(&route, Delivery::Fanout).await.unwrap()
    }

    fn notify(uid: u32) -> OfflineOpNotify {
        OfflineOpNotify {
            uid,
            seq: 9,
            ..OfflineOpNotify::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_push_reaches_the_game_node_reports() {
        let (bus, mut tasks) = (InProcessBus::new(), JoinSet::new());
        fake_node(&bus, &mut tasks).await;
        let mut inbox = game_inbox(&bus, 4).await;
        let pusher = Pusher::new(broker(&bus, ServiceKind::Multi, 1), MultiService::Offline);

        let pushed = pusher
            .push(&game::PUSH_OFFLINE_OP, Uid(1), &notify(1))
            .await;
        assert_eq!(
            pushed.unwrap(),
            Pushed::Delivered(ServerId::new(4).unwrap())
        );
        let received = inbox.next().await.unwrap();
        assert_eq!(received.message, notify(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_pending_or_save_wait_player_is_not_pushed() {
        let (bus, mut tasks) = (InProcessBus::new(), JoinSet::new());
        fake_node(&bus, &mut tasks).await;
        let (mut four, mut five) = (game_inbox(&bus, 4).await, game_inbox(&bus, 5).await);
        let pusher = Pusher::new(broker(&bus, ServiceKind::Multi, 1), MultiService::Offline);

        for uid in [2, 3, 4] {
            let pushed = pusher
                .push(&game::PUSH_OFFLINE_OP, Uid(uid), &notify(uid))
                .await;
            assert_eq!(pushed.unwrap(), Pushed::Offline);
        }
        let online = pusher
            .locate(&[Uid(1), Uid(2), Uid(3), Uid(4)])
            .await
            .unwrap();
        assert_eq!(online, HashMap::from([(Uid(1), ServerId::new(4).unwrap())]));

        let quiet = Duration::from_secs(1);
        assert!(tokio::time::timeout(quiet, four.next()).await.is_err());
        assert!(tokio::time::timeout(quiet, five.next()).await.is_err());
    }
}
