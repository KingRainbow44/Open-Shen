//! Every subject constant, one module per serving service.

pub mod dbgate {
    use crate::identity::ServiceKind;
    use crate::proto::{
        AppendGachaRecordsReq, AppendGachaRecordsRsp, AppendOfflineOpReq, AppendOfflineOpRsp,
        BanUidReq, DeleteBlocksReq, DeleteBlocksRsp, DeleteDeadOfflineOpReq,
        DeleteDeadOfflineOpRsp, FindPlayerReq, FindPlayerRsp, GetPlayerUidReq, GetPlayerUidRsp,
        ImportPlayerReq, ImportPlayerRsp, ListDeadOfflineOpsReq, ListDeadOfflineOpsRsp,
        ListGachaRecordsReq, ListGachaRecordsRsp, ListOfflineOpsReq, ListOfflineOpsRsp,
        LoadBlocksReq, LoadBlocksRsp, LoadHomeReq, LoadHomeRsp, LoadPlayerReq, LoadPlayerRsp,
        ParkOfflineOpReq, ParkOfflineOpRsp, SaveBlocksReq, SaveBlocksRsp, SaveHomeReq, SaveHomeRsp,
        SavePlayerReq, SavePlayerRsp, TrimOfflineOpsReq, TrimOfflineOpsRsp, UidReq, UidStandingRsp,
    };
    use crate::typed::Rpc;

    pub const PLAYER_UID: Rpc<GetPlayerUidReq, GetPlayerUidRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.uid");
    pub const PLAYER_LOAD: Rpc<LoadPlayerReq, LoadPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.load");
    pub const PLAYER_SAVE: Rpc<SavePlayerReq, SavePlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.save");
    pub const PLAYER_FIND: Rpc<FindPlayerReq, FindPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.find");
    pub const PLAYER_IMPORT: Rpc<ImportPlayerReq, ImportPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.import");
    pub const PLAYER_BAN: Rpc<BanUidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.ban");
    pub const PLAYER_UNBAN: Rpc<UidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.unban");
    pub const PLAYER_DELETE: Rpc<UidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.delete");
    pub const PLAYER_REACTIVATE: Rpc<UidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.reactivate");
    pub const BLOCK_LOAD: Rpc<LoadBlocksReq, LoadBlocksRsp> =
        Rpc::new(ServiceKind::Dbgate, "block.load");
    pub const BLOCK_SAVE: Rpc<SaveBlocksReq, SaveBlocksRsp> =
        Rpc::new(ServiceKind::Dbgate, "block.save");
    pub const BLOCK_DELETE: Rpc<DeleteBlocksReq, DeleteBlocksRsp> =
        Rpc::new(ServiceKind::Dbgate, "block.delete");
    pub const HOME_LOAD: Rpc<LoadHomeReq, LoadHomeRsp> = Rpc::new(ServiceKind::Dbgate, "home.load");
    pub const HOME_SAVE: Rpc<SaveHomeReq, SaveHomeRsp> = Rpc::new(ServiceKind::Dbgate, "home.save");
    pub const OFFLINE_OP_APPEND: Rpc<AppendOfflineOpReq, AppendOfflineOpRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.append");
    pub const OFFLINE_OP_LIST: Rpc<ListOfflineOpsReq, ListOfflineOpsRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.list");
    pub const OFFLINE_OP_TRIM: Rpc<TrimOfflineOpsReq, TrimOfflineOpsRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.trim");
    pub const OFFLINE_OP_PARK: Rpc<ParkOfflineOpReq, ParkOfflineOpRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.park");
    pub const OFFLINE_OP_DEAD_LIST: Rpc<ListDeadOfflineOpsReq, ListDeadOfflineOpsRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.dead.list");
    pub const OFFLINE_OP_DEAD_DELETE: Rpc<DeleteDeadOfflineOpReq, DeleteDeadOfflineOpRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.dead.delete");
    pub const GACHA_APPEND: Rpc<AppendGachaRecordsReq, AppendGachaRecordsRsp> =
        Rpc::new(ServiceKind::Dbgate, "gacha.append");
    pub const GACHA_LIST: Rpc<ListGachaRecordsReq, ListGachaRecordsRsp> =
        Rpc::new(ServiceKind::Dbgate, "gacha.list");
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
        regional
            .map(|kind| server::PING.to(&dev, kind, id).unwrap().subject)
            .collect()
    }

    fn dbgate_subjects() -> Vec<Subject> {
        let dev = Scope::Region(Region::new("dev").unwrap());
        vec![
            dbgate::PLAYER_UID.to(&dev).unwrap().subject,
            dbgate::PLAYER_LOAD.to(&dev).unwrap().subject,
            dbgate::PLAYER_SAVE.to(&dev).unwrap().subject,
            dbgate::PLAYER_FIND.to(&dev).unwrap().subject,
            dbgate::PLAYER_IMPORT.to(&dev).unwrap().subject,
            dbgate::PLAYER_BAN.to(&dev).unwrap().subject,
            dbgate::PLAYER_UNBAN.to(&dev).unwrap().subject,
            dbgate::PLAYER_DELETE.to(&dev).unwrap().subject,
            dbgate::PLAYER_REACTIVATE.to(&dev).unwrap().subject,
            dbgate::BLOCK_LOAD.to(&dev).unwrap().subject,
            dbgate::BLOCK_SAVE.to(&dev).unwrap().subject,
            dbgate::BLOCK_DELETE.to(&dev).unwrap().subject,
            dbgate::HOME_LOAD.to(&dev).unwrap().subject,
            dbgate::HOME_SAVE.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_APPEND.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_LIST.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_TRIM.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_PARK.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_DEAD_LIST.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_DEAD_DELETE.to(&dev).unwrap().subject,
            dbgate::GACHA_APPEND.to(&dev).unwrap().subject,
            dbgate::GACHA_LIST.to(&dev).unwrap().subject,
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

    #[test]
    fn every_dbgate_subject_is_valid_and_unique_in_the_catalogue() {
        let mut subjects = catalogue_subjects();
        subjects.extend(dbgate_subjects());
        let unique: HashSet<_> = subjects.iter().collect();
        assert_eq!(unique.len(), subjects.len());
        for subject in &subjects {
            assert_eq!(&Subject::parse(subject.as_str()).unwrap(), subject);
        }
    }
}
