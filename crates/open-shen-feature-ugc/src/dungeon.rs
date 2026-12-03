use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AddNewUgcDungeonReq, AddNewUgcDungeonRsp, ChangePublishedUgcDungeonSettingReq,
    ChangePublishedUgcDungeonSettingRsp, ChangeUgcDungeonEditRoomReq, ChangeUgcDungeonEditRoomRsp,
    CheckUgcDungeonFeatureSwitchReq, CheckUgcDungeonFeatureSwitchRsp, DelUgcDungeonReq,
    DelUgcDungeonRsp, EditUgcDungeonReq, EditUgcDungeonRsp, EnterUgcDungeonReq, EnterUgcDungeonRsp,
    GetUgcDungeonBriefListReq, GetUgcDungeonBriefListRsp, LikeUgcDungeonReq, LikeUgcDungeonRsp,
    PublishUgcDungeonReq, PublishUgcDungeonRsp, RestartUgcDungeonReq, RestartUgcDungeonRsp,
    SaveUgcDungeonDataReq, SaveUgcDungeonDataRsp, SaveUgcDungeonDeploymentReq,
    SaveUgcDungeonDeploymentRsp, UgcDungeonBackToEditReq, UgcDungeonBackToEditRsp,
    UgcDungeonCandidateTeamCreateReq, UgcDungeonCandidateTeamCreateRsp, UgcDungeonExitStuckReq,
    UgcDungeonExitStuckRsp, UgcDungeonImportReq, UgcDungeonImportRsp,
    UgcDungeonOpStarredDungeonReq, UgcDungeonOpStarredDungeonRsp, UgcDungeonOpStarredRoomReq,
    UgcDungeonOpStarredRoomRsp, UgcDungeonStarredDungeonAndRoomNotify,
    UgcDungeonSwitchRoomInviteReplyReq, UgcDungeonSwitchRoomInviteReplyRsp,
    UgcDungeonSwitchRoomReq, UgcDungeonSwitchRoomRsp, UgcGetShopGadgetInfoReq,
    UgcGetShopGadgetInfoRsp, UgcPlayerAssembleBuffReq, UgcPlayerAssembleBuffRsp,
    UgcPlayerBuyItemInShopReq, UgcPlayerBuyItemInShopRsp, UgcPlayerBuyTowerReq,
    UgcPlayerBuyTowerRsp, UgcPlayerOpenChestReq, UgcPlayerOpenChestRsp, UgcPlayerTowerLevelUpReq,
    UgcPlayerTowerLevelUpRsp, UgcPlayerTowerRemoveReq, UgcPlayerTowerRemoveRsp,
    UgcSetUpAvatarTeamReq, UgcSetUpAvatarTeamRsp,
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

pub(crate) fn enter(_: &mut World, _: &HandlerCtx, req: EnterUgcDungeonReq) -> EnterUgcDungeonRsp {
    EnterUgcDungeonRsp {
        enter_type: req.enter_type,
        retcode: EDIT_CLOSED.0,
        ..EnterUgcDungeonRsp::default()
    }
}

pub(crate) fn add_new(
    _: &mut World,
    _: &HandlerCtx,
    _: AddNewUgcDungeonReq,
) -> AddNewUgcDungeonRsp {
    AddNewUgcDungeonRsp {
        retcode: EDIT_CLOSED.0,
        ..AddNewUgcDungeonRsp::default()
    }
}

pub(crate) fn save_data(
    _: &mut World,
    _: &HandlerCtx,
    _: SaveUgcDungeonDataReq,
) -> SaveUgcDungeonDataRsp {
    SaveUgcDungeonDataRsp {
        retcode: EDIT_CLOSED.0,
        ..SaveUgcDungeonDataRsp::default()
    }
}

pub(crate) fn del(_: &mut World, _: &HandlerCtx, req: DelUgcDungeonReq) -> DelUgcDungeonRsp {
    DelUgcDungeonRsp {
        guid: req.guid,
        retcode: EDIT_CLOSED.0,
        ..DelUgcDungeonRsp::default()
    }
}

pub(crate) fn change_edit_room(
    _: &mut World,
    _: &HandlerCtx,
    req: ChangeUgcDungeonEditRoomReq,
) -> ChangeUgcDungeonEditRoomRsp {
    ChangeUgcDungeonEditRoomRsp {
        guid: req.guid,
        retcode: EDIT_CLOSED.0,
        room_id: req.room_id,
        ..ChangeUgcDungeonEditRoomRsp::default()
    }
}

pub(crate) fn edit(_: &mut World, _: &HandlerCtx, _: EditUgcDungeonReq) -> EditUgcDungeonRsp {
    EditUgcDungeonRsp {
        retcode: EDIT_CLOSED.0,
        ..EditUgcDungeonRsp::default()
    }
}

pub(crate) fn save_deployment(
    _: &mut World,
    _: &HandlerCtx,
    _: SaveUgcDungeonDeploymentReq,
) -> SaveUgcDungeonDeploymentRsp {
    SaveUgcDungeonDeploymentRsp {
        retcode: EDIT_CLOSED.0,
        ..SaveUgcDungeonDeploymentRsp::default()
    }
}

pub(crate) fn exit_stuck(
    _: &mut World,
    _: &HandlerCtx,
    _: UgcDungeonExitStuckReq,
) -> UgcDungeonExitStuckRsp {
    UgcDungeonExitStuckRsp {
        retcode: EDIT_CLOSED.0,
        ..UgcDungeonExitStuckRsp::default()
    }
}

pub(crate) fn switch_room(
    _: &mut World,
    _: &HandlerCtx,
    _: UgcDungeonSwitchRoomReq,
) -> UgcDungeonSwitchRoomRsp {
    UgcDungeonSwitchRoomRsp {
        retcode: EDIT_CLOSED.0,
        ..UgcDungeonSwitchRoomRsp::default()
    }
}

pub(crate) fn reply_switch_room_invite(
    _: &mut World,
    _: &HandlerCtx,
    _: UgcDungeonSwitchRoomInviteReplyReq,
) -> UgcDungeonSwitchRoomInviteReplyRsp {
    UgcDungeonSwitchRoomInviteReplyRsp {
        retcode: EDIT_CLOSED.0,
        ..UgcDungeonSwitchRoomInviteReplyRsp::default()
    }
}

pub(crate) fn restart(
    _: &mut World,
    _: &HandlerCtx,
    _: RestartUgcDungeonReq,
) -> RestartUgcDungeonRsp {
    RestartUgcDungeonRsp {
        retcode: EDIT_CLOSED.0,
        ..RestartUgcDungeonRsp::default()
    }
}

pub(crate) fn back_to_edit(
    _: &mut World,
    _: &HandlerCtx,
    _: UgcDungeonBackToEditReq,
) -> UgcDungeonBackToEditRsp {
    UgcDungeonBackToEditRsp {
        retcode: EDIT_CLOSED.0,
        ..UgcDungeonBackToEditRsp::default()
    }
}

pub(crate) fn set_up_avatar_team(
    _: &mut World,
    _: &HandlerCtx,
    _: UgcSetUpAvatarTeamReq,
) -> UgcSetUpAvatarTeamRsp {
    UgcSetUpAvatarTeamRsp {
        retcode: EDIT_CLOSED.0,
        ..UgcSetUpAvatarTeamRsp::default()
    }
}

pub(crate) fn import(_: &mut World, _: &HandlerCtx, _: UgcDungeonImportReq) -> UgcDungeonImportRsp {
    UgcDungeonImportRsp {
        retcode: EDIT_CLOSED.0,
        ..UgcDungeonImportRsp::default()
    }
}

pub(crate) fn get_shop_gadget_info(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcGetShopGadgetInfoReq,
) -> UgcGetShopGadgetInfoRsp {
    UgcGetShopGadgetInfoRsp {
        group_id: req.group_id,
        retcode: EDIT_CLOSED.0,
        shop_guid: req.shop_guid,
        ..UgcGetShopGadgetInfoRsp::default()
    }
}

pub(crate) fn buy_tower(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcPlayerBuyTowerReq,
) -> UgcPlayerBuyTowerRsp {
    UgcPlayerBuyTowerRsp {
        group_id: req.group_id,
        retcode: EDIT_CLOSED.0,
        tower_guid: req.tower_guid,
        ..UgcPlayerBuyTowerRsp::default()
    }
}

pub(crate) fn assemble_buff(
    _: &mut World,
    _: &HandlerCtx,
    _: UgcPlayerAssembleBuffReq,
) -> UgcPlayerAssembleBuffRsp {
    UgcPlayerAssembleBuffRsp {
        retcode: EDIT_CLOSED.0,
        ..UgcPlayerAssembleBuffRsp::default()
    }
}

pub(crate) fn open_chest(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcPlayerOpenChestReq,
) -> UgcPlayerOpenChestRsp {
    UgcPlayerOpenChestRsp {
        chest_guid: req.chest_guid,
        group_id: req.group_id,
        retcode: EDIT_CLOSED.0,
        ..UgcPlayerOpenChestRsp::default()
    }
}

pub(crate) fn tower_level_up(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcPlayerTowerLevelUpReq,
) -> UgcPlayerTowerLevelUpRsp {
    UgcPlayerTowerLevelUpRsp {
        entity_id: req.entity_id,
        retcode: EDIT_CLOSED.0,
        ..UgcPlayerTowerLevelUpRsp::default()
    }
}

pub(crate) fn tower_remove(
    _: &mut World,
    _: &HandlerCtx,
    req: UgcPlayerTowerRemoveReq,
) -> UgcPlayerTowerRemoveRsp {
    UgcPlayerTowerRemoveRsp {
        entity_id: req.entity_id,
        retcode: EDIT_CLOSED.0,
        ..UgcPlayerTowerRemoveRsp::default()
    }
}

pub(crate) fn publish(
    _: &mut World,
    _: &HandlerCtx,
    req: PublishUgcDungeonReq,
) -> PublishUgcDungeonRsp {
    PublishUgcDungeonRsp {
        guid: req.guid,
        retcode: EDIT_CLOSED.0,
        ..PublishUgcDungeonRsp::default()
    }
}

pub(crate) fn change_published_setting(
    _: &mut World,
    _: &HandlerCtx,
    req: ChangePublishedUgcDungeonSettingReq,
) -> ChangePublishedUgcDungeonSettingRsp {
    ChangePublishedUgcDungeonSettingRsp {
        guid: req.guid,
        retcode: EDIT_CLOSED.0,
        ..ChangePublishedUgcDungeonSettingRsp::default()
    }
}

pub(crate) fn like(_: &mut World, _: &HandlerCtx, _: LikeUgcDungeonReq) -> LikeUgcDungeonRsp {
    LikeUgcDungeonRsp {
        retcode: EDIT_CLOSED.0,
        ..LikeUgcDungeonRsp::default()
    }
}

pub(crate) fn notify_starred(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = UgcDungeonStarredDungeonAndRoomNotify::default();
    send(world, Recipient::Player(uid), notify);
}
