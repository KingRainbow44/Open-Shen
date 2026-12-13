//! Server plugins at node: `node.player_online` and `node.player_offline`.

use std::collections::HashMap;
use std::sync::Arc;

use open_shen_plugin_host::PluginHost;
use open_shen_plugin_host::wit::events::{Event, EventKind, PlayerPresence, PlayerRef};
use open_shen_transport::ServerId;
use open_shen_types::Uid;

pub(crate) const RAISED: &[EventKind] =
    &[EventKind::NodePlayerOnline, EventKind::NodePlayerOffline];

/// The players last raised online, diffed against the store after each batch.
#[derive(Default)]
pub(crate) struct Presence {
    host: Option<Arc<PluginHost>>,
    raised: HashMap<Uid, ServerId>,
}

impl Presence {
    pub(crate) fn new(host: Option<Arc<PluginHost>>) -> Self {
        Self { host, raised: HashMap::new() }
    }

    /// Drops the players `gone` names without raising them offline: another node holds them now.
    pub(crate) fn forget(&mut self, gone: impl Fn(Uid) -> bool) {
        self.raised.retain(|uid, _| !gone(*uid));
    }

    /// Raises online for a new or moved player and offline for one gone.
    pub(crate) fn sync(&mut self, online: impl Iterator<Item = (Uid, ServerId)>) {
        let Some(host) = &self.host else {
            return;
        };
        if !RAISED.iter().any(|kind| host.listens(*kind)) {
            return;
        }

        // O(players) per message that may move one, paid only while a plugin listens.
        let online: HashMap<Uid, ServerId> = online.collect();
        for (uid, game) in &online {
            if self.raised.get(uid) == Some(game) {
                continue;
            }
            let presence = PlayerPresence { uid: uid.0, game_id: game.get() };
            host.raise(EventKind::NodePlayerOnline, || {
                Event::NodePlayerOnline(presence)
            });
        }
        for uid in self.raised.keys().filter(|uid| !online.contains_key(uid)) {
            let player = PlayerRef { uid: uid.0 };
            host.raise(EventKind::NodePlayerOffline, || {
                Event::NodePlayerOffline(player)
            });
        }

        self.raised = online;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_plugin_host::fixtures::{Fixtures, command};
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::{ServerChange, ServerChangedNotify, ServerInfo};
    use open_shen_transport::{
        Broker, Context, Identity, InProcessBus, Region, Scope, ServiceKind,
    };

    use super::*;

    const HEARD: &str = "command.register";
    const ONLINE: &str = "event.node.node.player_online";
    const OFFLINE: &str = "event.node.node.player_offline";
    const CHANGED: &str = "event.node.node.server_changed";

    fn identity() -> Identity {
        let scope = Scope::Region(Region::new("dev").unwrap());
        Identity::new(scope, ServiceKind::Node, game(1)).unwrap()
    }

    fn presence(test: &str, nodes: &[&str]) -> (Fixtures, Presence) {
        let fixtures = Fixtures::new(test).add("rules", "service_rules", "node", nodes, "");
        let host = fixtures.host(&identity(), RAISED);

        (fixtures, Presence::new(Some(Arc::new(host))))
    }

    fn game(id: u32) -> ServerId {
        ServerId::new(id).unwrap()
    }

    fn heard(presence: &Presence) -> String {
        command(presence.host.as_ref().unwrap(), "rules", "heard")
    }

    #[test]
    fn a_login_a_move_and_a_logout_are_each_raised_once() {
        let (_fixtures, mut presence) = presence("node-presence", &[HEARD, ONLINE, OFFLINE]);

        presence.sync([(Uid(7), game(2))].into_iter());
        presence.sync([(Uid(7), game(2))].into_iter());
        presence.sync([(Uid(7), game(3))].into_iter());
        presence.sync(std::iter::empty());

        assert_eq!(
            heard(&presence),
            "7 online on game 2\n7 online on game 3\n7 offline"
        );
    }

    #[test]
    fn nothing_is_tracked_while_no_plugin_listens() {
        let (_fixtures, mut presence) = presence("node-deaf", &[HEARD]);

        presence.sync([(Uid(7), game(2))].into_iter());

        assert!(presence.raised.is_empty());
        assert_eq!(heard(&presence), "");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_change_node_publishes_reaches_its_own_plugins() {
        let (_fixtures, presence) = presence("node-changed", &[HEARD, CHANGED]);
        let bus = InProcessBus::new();
        let config = toml::from_str("kind = \"in_process\"").unwrap();
        let broker = Broker::in_process(&bus, identity(), &config);
        let host = presence.host.as_ref().unwrap();
        host.connect(&broker, None).await.unwrap();

        let server = ServerInfo {
            kind: ServiceKind::Gate as u32,
            server_id: 4,
            ..ServerInfo::default()
        };
        let notify = ServerChangedNotify {
            server: Some(server),
            change: ServerChange::UP,
            ..ServerChangedNotify::default()
        };
        let topic = broker.topic(&node::SERVER_CHANGED);
        broker
            .publish(&topic, &notify, &Context::default())
            .await
            .unwrap();

        let mut heard = String::new();
        for _ in 0..500 {
            heard = command(host, "rules", "heard");
            if !heard.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(heard, "ServiceKind::Gate 4 ServerState::Up");
    }
}
