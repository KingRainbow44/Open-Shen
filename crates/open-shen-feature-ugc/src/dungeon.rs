use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    CheckUgcDungeonFeatureSwitchReq, CheckUgcDungeonFeatureSwitchRsp, GetUgcDungeonBriefListReq,
    GetUgcDungeonBriefListRsp, UgcDungeonCandidateTeamCreateReq, UgcDungeonCandidateTeamCreateRsp,
    UgcDungeonOpStarredDungeonReq, UgcDungeonOpStarredDungeonRsp, UgcDungeonOpStarredRoomReq,
    UgcDungeonOpStarredRoomRsp, UgcDungeonStarredDungeonAndRoomNotify, UgcPlayerBuyItemInShopReq,
    UgcPlayerBuyItemInShopRsp,
};
use open_shen_types::Retcode;

const EDIT_CLOSED: Retcode = Retcode::UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN;

pub(crate) fn check_feature_switch(
    _: &mut World,
    _: &HandlerCtx,
    _: CheckUgcDungeonFeatureSwitchReq,
) -> CheckUgcDungeonFeatureSwitchRsp {
    CheckUgcDungeonFeatureSwitchRsp::default()
}

pub(crate) fn get_brief_list(
    _: &mut World,
    _: &HandlerCtx,
    req: GetUgcDungeonBriefListReq,
) -> GetUgcDungeonBriefListRsp {
    GetUgcDungeonBriefListRsp {
        get_brief_type: req.get_brief_type,
        ..GetUgcDungeonBriefListRsp::default()
    }
}

pub(crate) fn op_starred_dungeon(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcDungeonOpStarredDungeonReq,
) -> UgcDungeonOpStarredDungeonRsp {
    UgcDungeonOpStarredDungeonRsp {
        is_add: req.is_add,
        retcode: EDIT_CLOSED.0,
        dungeon_guid: req.dungeon_guid,
        ..UgcDungeonOpStarredDungeonRsp::default()
    }
}

pub(crate) fn op_starred_room(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcDungeonOpStarredRoomReq,
) -> UgcDungeonOpStarredRoomRsp {
    UgcDungeonOpStarredRoomRsp {
        dungeon_guid: req.dungeon_guid,
        is_add: req.is_add,
        retcode: EDIT_CLOSED.0,
        room_id: req.room_id,
        ..UgcDungeonOpStarredRoomRsp::default()
    }
}

pub(crate) fn create_candidate_team(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcDungeonCandidateTeamCreateReq,
) -> UgcDungeonCandidateTeamCreateRsp {
    UgcDungeonCandidateTeamCreateRsp {
        retcode: EDIT_CLOSED.0,
        enter_type: req.enter_type,
        ..UgcDungeonCandidateTeamCreateRsp::default()
    }
}

pub(crate) fn buy_item_in_shop(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcPlayerBuyItemInShopReq,
) -> UgcPlayerBuyItemInShopRsp {
    UgcPlayerBuyItemInShopRsp {
        group_id: req.group_id,
        retcode: EDIT_CLOSED.0,
        shop_guid: req.shop_guid,
        ..UgcPlayerBuyItemInShopRsp::default()
    }
}

pub(crate) fn notify_starred(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = UgcDungeonStarredDungeonAndRoomNotify::default();
    send(world, Recipient::Player(uid), notify);
}
