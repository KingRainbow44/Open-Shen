//! The region's servers by kind, as node lists them and tells their changes.

use std::collections::{BTreeMap, HashMap};

use open_shen_transport::proto::{ServerChange, ServerChangedNotify, ServerInfo};
use open_shen_transport::{Scope, ServiceKind};

use crate::wit::events::{ServerChange as Change, ServerState};
use crate::wit::types::{self, Peer, ServerRef};

/// Incarnations by kind, then server id.
#[derive(Debug, Default)]
pub(crate) struct Peers(HashMap<ServiceKind, BTreeMap<u32, u64>>);

impl Peers {
    /// Replaces what was known with node's list.
    pub(crate) fn listed(&mut self, servers: &[ServerInfo]) {
        self.0.clear();
        for server in servers {
            if let Some(kind) = kind_of(server) {
                self.0
                    .entry(kind)
                    .or_default()
                    .insert(server.server_id, server.incarnation);
            }
        }
    }

    /// The change for plugins to hear, none for one this build can't read.
    pub(crate) fn changed(&mut self, notify: &ServerChangedNotify) -> Option<Change> {
        let server = notify.server.as_ref()?;
        let kind = kind_of(server)?;
        let servers = self.0.entry(kind).or_default();
        let state = match notify.change {
            ServerChange::UP => {
                servers.insert(server.server_id, server.incarnation);
                ServerState::Up
            }
            ServerChange::DOWN => {
                servers.remove(&server.server_id);
                ServerState::Down
            }
            _ => return None,
        };

        let server = ServerRef {
            kind: wit_service(kind),
            server_id: server.server_id,
        };
        Some(Change { server, state })
    }

    /// Lowest server id first.
    pub(crate) fn of(&self, kind: ServiceKind) -> Vec<Peer> {
        let Some(servers) = self.0.get(&kind) else {
            return Vec::new();
        };

        servers
            .iter()
            .map(|(&server_id, &incarnation)| Peer { server_id, incarnation })
            .collect()
    }
}

fn kind_of(server: &ServerInfo) -> Option<ServiceKind> {
    ServiceKind::from_u8(u8::try_from(server.kind).ok()?)
}

pub(crate) fn region(scope: &Scope) -> Option<String> {
    match scope {
        Scope::Global => None,
        Scope::Region(region) => Some(region.as_str().to_owned()),
    }
}

pub(crate) fn wit_service(kind: ServiceKind) -> types::ServiceKind {
    match kind {
        ServiceKind::Sdk => types::ServiceKind::Sdk,
        ServiceKind::Dispatch => types::ServiceKind::Dispatch,
        ServiceKind::Gate => types::ServiceKind::Gate,
        ServiceKind::Node => types::ServiceKind::Node,
        ServiceKind::Game => types::ServiceKind::Game,
        ServiceKind::Dbgate => types::ServiceKind::Dbgate,
        ServiceKind::Multi => types::ServiceKind::Multi,
        ServiceKind::Admin => types::ServiceKind::Admin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wit::types::ServiceKind as WitKind;

    fn info(kind: ServiceKind, server_id: u32, incarnation: u64) -> ServerInfo {
        ServerInfo {
            kind: u32::from(kind as u8),
            server_id,
            incarnation,
            ..ServerInfo::default()
        }
    }

    fn notify(server: ServerInfo, change: ServerChange) -> ServerChangedNotify {
        ServerChangedNotify {
            server: Some(server),
            change,
            ..ServerChangedNotify::default()
        }
    }

    fn ids(peers: &Peers, kind: ServiceKind) -> Vec<(u32, u64)> {
        let listed = peers.of(kind).into_iter();

        listed
            .map(|peer| (peer.server_id, peer.incarnation))
            .collect()
    }

    #[test]
    fn the_list_names_each_kinds_servers_lowest_id_first() {
        let mut peers = Peers::default();
        peers.listed(&[
            info(ServiceKind::Game, 2, 20),
            info(ServiceKind::Gate, 1, 10),
            info(ServiceKind::Game, 1, 11),
        ]);

        assert_eq!(ids(&peers, ServiceKind::Game), [(1, 11), (2, 20)]);
        assert_eq!(ids(&peers, ServiceKind::Gate), [(1, 10)]);
        assert!(ids(&peers, ServiceKind::Multi).is_empty());
    }

    #[test]
    fn a_new_list_replaces_the_old_one() {
        let mut peers = Peers::default();
        peers.listed(&[info(ServiceKind::Game, 1, 11)]);

        peers.listed(&[info(ServiceKind::Game, 2, 20)]);

        assert_eq!(ids(&peers, ServiceKind::Game), [(2, 20)]);
    }

    #[test]
    fn a_server_coming_up_joins_and_one_going_down_leaves() {
        let mut peers = Peers::default();
        peers.listed(&[info(ServiceKind::Game, 1, 11)]);

        let up = peers.changed(&notify(info(ServiceKind::Game, 2, 20), ServerChange::UP));
        let down = peers.changed(&notify(info(ServiceKind::Game, 1, 11), ServerChange::DOWN));

        assert_eq!(ids(&peers, ServiceKind::Game), [(2, 20)]);
        assert!(matches!(
            up,
            Some(Change {
                server: ServerRef { kind: WitKind::Game, server_id: 2 },
                state: ServerState::Up
            })
        ));
        assert!(matches!(
            down,
            Some(Change { state: ServerState::Down, .. })
        ));
    }

    #[test]
    fn a_change_of_an_unknown_kind_or_shape_is_ignored() {
        let mut peers = Peers::default();
        let unknown = ServerInfo { kind: 99, server_id: 1, ..ServerInfo::default() };

        assert!(peers.changed(&notify(unknown, ServerChange::UP)).is_none());
        let none = notify(info(ServiceKind::Game, 1, 11), ServerChange::NONE);
        assert!(peers.changed(&none).is_none());
        assert!(peers.changed(&ServerChangedNotify::default()).is_none());
        assert!(ids(&peers, ServiceKind::Game).is_empty());
    }
}
