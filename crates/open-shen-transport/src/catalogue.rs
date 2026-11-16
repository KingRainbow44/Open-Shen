//! Every subject constant, one module per serving service.

pub mod dispatch {
    use crate::proto::GateHeartbeatNotify;
    use crate::typed::Topic;

    /// `G.dispatch.gate.heartbeat`, fan-out so every dispatch instance keeps its own gate table.
    pub const GATE_HEARTBEAT: Topic<GateHeartbeatNotify> =
        Topic::new(crate::identity::ServiceKind::Dispatch, "gate.heartbeat");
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
        let mut subjects: Vec<_> = regional
            .map(|kind| server::PING.to(&dev, kind, id).unwrap().subject)
            .collect();
        subjects.push(dispatch::GATE_HEARTBEAT.to(&dev).unwrap().subject);
        subjects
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
