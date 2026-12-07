use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    BackPlayCustomDungeonOfficialReq, BackPlayCustomDungeonOfficialRsp, ChangeCustomDungeonRoomReq,
    ChangeCustomDungeonRoomRsp, EnterCustomDungeonReq, EnterCustomDungeonRsp,
    ExitCustomDungeonTryReq, ExitCustomDungeonTryRsp, GetCustomDungeonReq, GetCustomDungeonRsp,
    GetRecommendCustomDungeonReq, GetRecommendCustomDungeonRsp, GetStoreCustomDungeonReq,
    GetStoreCustomDungeonRsp, LikeCustomDungeonReq, LikeCustomDungeonRsp, OutStuckCustomDungeonReq,
    OutStuckCustomDungeonRsp, PublishCustomDungeonReq, PublishCustomDungeonRsp,
    RemoveCustomDungeonReq, RemoveCustomDungeonRsp, ReplayCustomDungeonReq, ReplayCustomDungeonRsp,
    SaveCustomDungeonRoomReq, SaveCustomDungeonRoomRsp, SearchCustomDungeonReq,
    SearchCustomDungeonRsp, StoreCustomDungeonReq, StoreCustomDungeonRsp, TryCustomDungeonReq,
    TryCustomDungeonRsp,
};
use open_shen_types::Retcode;

/// The client's answer while the player has no UGC server group.
///
/// This server assigns none.
const CLOSED: Retcode = Retcode::CUSTOM_DUNGEON_NOT_OPEN;

pub(crate) fn get_custom_dungeon(
    _: &mut World,
    _: &HandlerCtx,
    _: GetCustomDungeonReq,
) -> GetCustomDungeonRsp {
    GetCustomDungeonRsp {
        retcode: CLOSED.0,
        ..GetCustomDungeonRsp::default()
    }
}

pub(crate) fn get_recommend(
    _: &mut World,
    _: &HandlerCtx,
    _: GetRecommendCustomDungeonReq,
) -> GetRecommendCustomDungeonRsp {
    GetRecommendCustomDungeonRsp {
        retcode: CLOSED.0,
        ..GetRecommendCustomDungeonRsp::default()
    }
}

pub(crate) fn get_store(
    _: &mut World,
    _: &HandlerCtx,
    _: GetStoreCustomDungeonReq,
) -> GetStoreCustomDungeonRsp {
    GetStoreCustomDungeonRsp {
        retcode: CLOSED.0,
        ..GetStoreCustomDungeonRsp::default()
    }
}

pub(crate) fn search(
    _: &mut World,
    _: &HandlerCtx,
    _: SearchCustomDungeonReq,
) -> SearchCustomDungeonRsp {
    SearchCustomDungeonRsp {
        retcode: CLOSED.0,
        ..SearchCustomDungeonRsp::default()
    }
}

pub(crate) fn enter(
    _: &mut World,
    _: &HandlerCtx,
    req: EnterCustomDungeonReq,
) -> EnterCustomDungeonRsp {
    EnterCustomDungeonRsp {
        enter_type: req.enter_type,
        retcode: CLOSED.0,
        ..EnterCustomDungeonRsp::default()
    }
}

pub(crate) fn try_room(
    _: &mut World,
    _: &HandlerCtx,
    req: TryCustomDungeonReq,
) -> TryCustomDungeonRsp {
    TryCustomDungeonRsp {
        room_id: req.room_id,
        retcode: CLOSED.0,
        ..TryCustomDungeonRsp::default()
    }
}

pub(crate) fn save_room(
    _: &mut World,
    _: &HandlerCtx,
    req: SaveCustomDungeonRoomReq,
) -> SaveCustomDungeonRoomRsp {
    SaveCustomDungeonRoomRsp {
        room_id: req.custom_dungeon_room.map_or(0, |room| room.room_id),
        retcode: CLOSED.0,
        ..SaveCustomDungeonRoomRsp::default()
    }
}

pub(crate) fn change_room(
    _: &mut World,
    _: &HandlerCtx,
    req: ChangeCustomDungeonRoomReq,
) -> ChangeCustomDungeonRoomRsp {
    ChangeCustomDungeonRoomRsp {
        room_id: req.room_id,
        retcode: CLOSED.0,
        ..ChangeCustomDungeonRoomRsp::default()
    }
}

pub(crate) fn publish(
    _: &mut World,
    _: &HandlerCtx,
    _: PublishCustomDungeonReq,
) -> PublishCustomDungeonRsp {
    PublishCustomDungeonRsp {
        retcode: CLOSED.0,
        ..PublishCustomDungeonRsp::default()
    }
}

pub(crate) fn remove(
    _: &mut World,
    _: &HandlerCtx,
    req: RemoveCustomDungeonReq,
) -> RemoveCustomDungeonRsp {
    RemoveCustomDungeonRsp {
        dungeon_guid: req.dungeon_guid,
        retcode: CLOSED.0,
        ..RemoveCustomDungeonRsp::default()
    }
}

pub(crate) fn store(
    _: &mut World,
    _: &HandlerCtx,
    _: StoreCustomDungeonReq,
) -> StoreCustomDungeonRsp {
    StoreCustomDungeonRsp {
        retcode: CLOSED.0,
        ..StoreCustomDungeonRsp::default()
    }
}

pub(crate) fn like(_: &mut World, _: &HandlerCtx, _: LikeCustomDungeonReq) -> LikeCustomDungeonRsp {
    LikeCustomDungeonRsp {
        retcode: CLOSED.0,
        ..LikeCustomDungeonRsp::default()
    }
}

pub(crate) fn replay(
    _: &mut World,
    _: &HandlerCtx,
    _: ReplayCustomDungeonReq,
) -> ReplayCustomDungeonRsp {
    ReplayCustomDungeonRsp {
        retcode: CLOSED.0,
        ..ReplayCustomDungeonRsp::default()
    }
}

pub(crate) fn back_play_official(
    _: &mut World,
    _: &HandlerCtx,
    _: BackPlayCustomDungeonOfficialReq,
) -> BackPlayCustomDungeonOfficialRsp {
    BackPlayCustomDungeonOfficialRsp {
        retcode: CLOSED.0,
        ..BackPlayCustomDungeonOfficialRsp::default()
    }
}

pub(crate) fn exit_try(
    _: &mut World,
    _: &HandlerCtx,
    _: ExitCustomDungeonTryReq,
) -> ExitCustomDungeonTryRsp {
    ExitCustomDungeonTryRsp {
        retcode: CLOSED.0,
        ..ExitCustomDungeonTryRsp::default()
    }
}

pub(crate) fn out_stuck(
    _: &mut World,
    _: &HandlerCtx,
    _: OutStuckCustomDungeonReq,
) -> OutStuckCustomDungeonRsp {
    OutStuckCustomDungeonRsp {
        retcode: CLOSED.0,
        ..OutStuckCustomDungeonRsp::default()
    }
}
