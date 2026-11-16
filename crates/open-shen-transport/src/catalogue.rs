//! Every subject constant, one module per serving service.

pub mod game {
    use crate::identity::ServiceKind;
    use crate::proto::KickPlayerNotify;
    use crate::typed::InstanceTopic;

    pub const PLAYER_KICK: InstanceTopic<KickPlayerNotify> =
        InstanceTopic::new(ServiceKind::Game, "player.kick");
}

pub mod node {
    use crate::identity::ServiceKind;
    use crate::proto::{
        ClaimHomeReq, ClaimHomeRsp, CommandServersReq, CommandServersRsp, HoldLoginsReq,
        HoldLoginsRsp, KickPlayerReq, KickPlayerRsp, ListCommandsReq, ListCommandsRsp,
        ListServersReq, ListServersRsp, LocateHomeReq, LocateHomeRsp, LocatePlayersReq,
        LocatePlayersRsp, LoginAbortNotify, LoginBeginReq, LoginBeginRsp, LoginCommitReq,
        LoginCommitRsp, NodeStartedNotify, OnlineCountReq, OnlineCountRsp, PlayerStatusNotify,
        ReannounceReq, ReannounceRsp, RegisterServerReq, RegisterServerRsp, ReleaseHomeNotify,
        ServerChangedNotify, ServerHeartbeatReq, ServerHeartbeatRsp, ServerUnreachableNotify,
        UnregisterServerNotify,
    };
    use crate::typed::{Rpc, Topic};

    const NODE: ServiceKind = ServiceKind::Node;

    pub const SERVER_REGISTER: Rpc<RegisterServerReq, RegisterServerRsp> =
        Rpc::new(NODE, "server.register");
    pub const SERVER_HEARTBEAT: Rpc<ServerHeartbeatReq, ServerHeartbeatRsp> =
        Rpc::new(NODE, "server.heartbeat");
    pub const SERVER_UNREGISTER: Topic<UnregisterServerNotify> =
        Topic::new(NODE, "server.unregister");
    pub const SERVER_LIST: Rpc<ListServersReq, ListServersRsp> = Rpc::new(NODE, "server.list");
    pub const SERVER_UNREACHABLE: Topic<ServerUnreachableNotify> =
        Topic::new(NODE, "server.unreachable");
    /// Fan-out; every other node topic is served by the node queue group.
    pub const SERVER_CHANGED: Topic<ServerChangedNotify> = Topic::new(NODE, "server.changed");
    /// Fan-out.
    pub const STARTED: Topic<NodeStartedNotify> = Topic::new(NODE, "started");
    pub const LOGIN_BEGIN: Rpc<LoginBeginReq, LoginBeginRsp> = Rpc::new(NODE, "login.begin");
    pub const LOGIN_COMMIT: Rpc<LoginCommitReq, LoginCommitRsp> = Rpc::new(NODE, "login.commit");
    pub const LOGIN_ABORT: Topic<LoginAbortNotify> = Topic::new(NODE, "login.abort");
    pub const PLAYER_STATUS: Topic<PlayerStatusNotify> = Topic::new(NODE, "player.status");
    pub const PLAYER_REANNOUNCE: Rpc<ReannounceReq, ReannounceRsp> =
        Rpc::new(NODE, "player.reannounce");
    pub const PLAYER_LOCATE: Rpc<LocatePlayersReq, LocatePlayersRsp> =
        Rpc::new(NODE, "player.locate");
    pub const PLAYER_KICK: Rpc<KickPlayerReq, KickPlayerRsp> = Rpc::new(NODE, "player.kick");
    pub const PLAYER_COUNT: Rpc<OnlineCountReq, OnlineCountRsp> = Rpc::new(NODE, "player.count");
    pub const PLAYER_HOLD: Rpc<HoldLoginsReq, HoldLoginsRsp> = Rpc::new(NODE, "player.hold");
    pub const HOME_CLAIM: Rpc<ClaimHomeReq, ClaimHomeRsp> = Rpc::new(NODE, "home.claim");
    pub const HOME_RELEASE: Topic<ReleaseHomeNotify> = Topic::new(NODE, "home.release");
    pub const HOME_LOCATE: Rpc<LocateHomeReq, LocateHomeRsp> = Rpc::new(NODE, "home.locate");
    pub const COMMANDS_LIST: Rpc<ListCommandsReq, ListCommandsRsp> =
        Rpc::new(NODE, "commands.list");
    pub const COMMAND_SERVERS: Rpc<CommandServersReq, CommandServersRsp> =
        Rpc::new(NODE, "command.servers");
}

pub mod server {
    use open_shen_common::proto::{PingReq, PingRsp};

    use crate::typed::KindRpc;

    /// `R.<kind>.{id}.server.ping`, answered by every regional server.
    pub const PING: KindRpc<PingReq, PingRsp> = KindRpc::new("server.ping");
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::identity::{Region, Scope, ServerId, ServiceKind};
    use crate::subject::Subject;

    fn catalogue_subjects() -> Vec<Subject> {
        let dev = Scope::Region(Region::new("dev").unwrap());
        let id = ServerId::new(1).unwrap();
        let regional = ServiceKind::ALL
            .into_iter()
            .filter(|kind| !kind.is_global());
        let mut subjects: Vec<Subject> = regional
            .map(|kind| server::PING.to(&dev, kind, id).unwrap().subject)
            .collect();
        subjects.push(game::PLAYER_KICK.to(&dev, id).unwrap().subject);
        subjects.extend(node_subjects(&dev));
        subjects
    }

    fn node_subjects(dev: &Scope) -> Vec<Subject> {
        use node::*;
        vec![
            SERVER_REGISTER.to(dev).unwrap().subject,
            SERVER_HEARTBEAT.to(dev).unwrap().subject,
            SERVER_UNREGISTER.to(dev).unwrap().subject,
            SERVER_LIST.to(dev).unwrap().subject,
            SERVER_UNREACHABLE.to(dev).unwrap().subject,
            SERVER_CHANGED.to(dev).unwrap().subject,
            STARTED.to(dev).unwrap().subject,
            LOGIN_BEGIN.to(dev).unwrap().subject,
            LOGIN_COMMIT.to(dev).unwrap().subject,
            LOGIN_ABORT.to(dev).unwrap().subject,
            PLAYER_STATUS.to(dev).unwrap().subject,
            PLAYER_REANNOUNCE.to(dev).unwrap().subject,
            PLAYER_LOCATE.to(dev).unwrap().subject,
            PLAYER_KICK.to(dev).unwrap().subject,
            PLAYER_COUNT.to(dev).unwrap().subject,
            PLAYER_HOLD.to(dev).unwrap().subject,
            HOME_CLAIM.to(dev).unwrap().subject,
            HOME_RELEASE.to(dev).unwrap().subject,
            HOME_LOCATE.to(dev).unwrap().subject,
            COMMANDS_LIST.to(dev).unwrap().subject,
            COMMAND_SERVERS.to(dev).unwrap().subject,
        ]
    }

    #[test]
    fn every_catalogue_subject_is_valid_and_unique() {
        let subjects = catalogue_subjects();
        let unique: HashSet<_> = subjects.iter().collect();
        assert_eq!(unique.len(), subjects.len());
        for subject in &subjects {
            assert_eq!(&Subject::parse(subject.as_str()).unwrap(), subject);
        }
    }
}
