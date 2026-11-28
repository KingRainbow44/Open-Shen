//! Home requests answered from the world alone; the seam runs the ones needing player facts.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    HomeAvatarSummonEventReq, HomeAvatarSummonEventRsp, HomeAvatarSummonFinishReq,
    HomeAvatarSummonFinishRsp, HomeChangeBgmReq, HomeChangeBgmRsp, HomeChangeEditModeReq,
    HomeChangeEditModeRsp, HomeClearGroupRecordReq, HomeClearGroupRecordRsp,
    HomeEnterEditModeFinishReq, HomeEnterEditModeFinishRsp, HomeGetArrangementInfoReq,
    HomeGetArrangementInfoRsp, HomeGetBasicInfoReq, HomeGetGroupRecordReq, HomeGetGroupRecordRsp,
    HomeGetOnlineStatusReq, HomeGetOnlineStatusRsp, HomeKickPlayerReq, HomeKickPlayerRsp,
    HomePictureFrameInfoNotify, HomePlantFieldNotify, HomePlantInfoNotify, HomePlantWeedReq,
    HomePlantWeedRsp, HomeSaveArrangementNoChangeReq, HomeSaveArrangementNoChangeRsp,
    HomeSceneJumpReq, HomeSceneJumpRsp, HomeTransferReq, HomeTransferRsp,
    HomeUpdatePictureFrameInfoReq, HomeUpdatePictureFrameInfoRsp,
};
use open_shen_types::{AvatarId, GroupId, Retcode, SceneId, Uid};

use crate::comfort::scene_comfort;
use crate::module::current_module;
use crate::records::{HomeGroupRecords, to_client};
use crate::root::home_root;
use crate::visitors::{HomeAction, HomeRole, require, role, visitors};

pub(crate) fn on_change_bgm(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeChangeBgmReq,
) -> HomeChangeBgmRsp {
    HomeChangeBgmRsp {
        retcode: retcode(crate::bgm::change_bgm(world, ctx.uid, req.bgm_id)),
        ..HomeChangeBgmRsp::default()
    }
}

pub(crate) fn on_change_edit_mode(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeChangeEditModeReq,
) -> HomeChangeEditModeRsp {
    let result = crate::edit::change_edit_mode(world, ctx.uid, req.is_enter_edit_mode);
    HomeChangeEditModeRsp {
        is_enter_edit_mode: req.is_enter_edit_mode,
        retcode: retcode(result),
        ..HomeChangeEditModeRsp::default()
    }
}

pub(crate) fn on_enter_edit_mode_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    _: HomeEnterEditModeFinishReq,
) -> HomeEnterEditModeFinishRsp {
    HomeEnterEditModeFinishRsp {
        retcode: retcode(crate::edit::enter_finish(world, ctx.uid)),
        ..HomeEnterEditModeFinishRsp::default()
    }
}

/// Official `onHomeGetBasicInfoReq`: no reply, and no notify outside a home world.
pub(crate) fn on_get_basic_info(world: &mut World, ctx: &HandlerCtx, _: HomeGetBasicInfoReq) {
    crate::root::notify_basic_info(world, Recipient::Player(ctx.uid));
}

/// Official `onHomeGetArrangementInfoReq`: the asked scenes of the current module, comfort fresh.
pub(crate) fn on_get_arrangement(
    world: &mut World,
    _: &HandlerCtx,
    req: HomeGetArrangementInfoReq,
) -> HomeGetArrangementInfoRsp {
    let data = world.resource::<GameData>().0.clone();
    let Some(module) = current_module(world) else {
        return HomeGetArrangementInfoRsp {
            retcode: Retcode::FAIL.0,
            ..HomeGetArrangementInfoRsp::default()
        };
    };
    let list = req
        .scene_id_list
        .iter()
        .filter_map(|scene_id| module.scenes.get(&SceneId(*scene_id)))
        .map(|scene| scene.to_client(&scene_comfort(data.home(), scene)))
        .collect();

    HomeGetArrangementInfoRsp {
        scene_arrangement_info_list: list,
        ..HomeGetArrangementInfoRsp::default()
    }
}

/// Official answers the retcode alone; the 7.2 editor stays on "Saving" until it comes.
pub(crate) fn on_save_no_change(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeSaveArrangementNoChangeReq,
) -> HomeSaveArrangementNoChangeRsp {
    let result = crate::edit::save_no_change(world, ctx.uid, SceneId(req.scene_id));
    HomeSaveArrangementNoChangeRsp {
        retcode: retcode(result),
        ..HomeSaveArrangementNoChangeRsp::default()
    }
}

pub(crate) fn on_scene_jump(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeSceneJumpReq,
) -> HomeSceneJumpRsp {
    let result = crate::scenes::jump(world, ctx.player, req.is_enter_room_scene);
    HomeSceneJumpRsp {
        is_enter_room_scene: req.is_enter_room_scene,
        retcode: retcode(result),
        ..HomeSceneJumpRsp::default()
    }
}

pub(crate) fn on_transfer(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeTransferReq,
) -> HomeTransferRsp {
    let result = if req.is_transfer_to_safe_point {
        crate::scenes::transfer_to_safe_point(world, ctx.player)
    } else {
        crate::scenes::transfer(world, ctx.player, req.guid, req.is_transfer_to_main_house)
    };
    HomeTransferRsp {
        retcode: retcode(result),
        ..HomeTransferRsp::default()
    }
}

/// Official `onServerHomeGetOnlineStatusReq` on the asker's home; the map's guest list reads it.
pub(crate) fn on_get_online_status(
    world: &mut World,
    ctx: &HandlerCtx,
    _: HomeGetOnlineStatusReq,
) -> HomeGetOnlineStatusRsp {
    // Official asks the asker's own home wherever they stand; this world answers its owner only.
    let own_home = home_root(world).is_some() && role(world, ctx.uid) == HomeRole::Owner;
    let player_info_list = if own_home {
        visitors(world)
            .into_iter()
            .filter_map(|uid| world.resource::<PlayerIndex>().get(uid))
            .filter_map(|player| world.get::<PlayerCard>(player))
            .map(|card| card.0.clone())
            .collect()
    } else {
        Vec::new()
    };

    HomeGetOnlineStatusRsp {
        player_info_list,
        ..HomeGetOnlineStatusRsp::default()
    }
}

pub(crate) fn on_kick(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeKickPlayerReq,
) -> HomeKickPlayerRsp {
    HomeKickPlayerRsp {
        is_kick_all: req.is_kick_all,
        target_uid: req.target_uid,
        retcode: retcode(kick(world, ctx.uid, &req)),
        ..HomeKickPlayerRsp::default()
    }
}

/// Handlers run in every world task; a co-op host is `WorldOwner` too.
fn kick(world: &mut World, uid: Uid, req: &HomeKickPlayerReq) -> Result<(), Retcode> {
    if home_root(world).is_none() {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    require(world, uid, HomeAction::Kick).map_err(|error| error.retcode())?;
    let targets = if req.is_kick_all {
        visitors(world)
    } else {
        vec![Uid(req.target_uid)]
    };
    for target in targets {
        crate::visitors::kick(world, target).map_err(|error| error.retcode())?;
    }
    Ok(())
}

pub(crate) fn on_plant_weed(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomePlantWeedReq,
) -> HomePlantWeedRsp {
    let result = crate::plant::weed(world, ctx.uid, req.field_guid, req.index);
    if result.is_ok() {
        notify_field(world, req.field_guid);
    }
    HomePlantWeedRsp {
        retcode: retcode(result),
        ..HomePlantWeedRsp::default()
    }
}

pub(crate) fn on_update_picture_frame(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeUpdatePictureFrameInfoReq,
) -> HomeUpdatePictureFrameInfoRsp {
    let info = req.picture_frame_info.unwrap_or_default();
    let result = crate::frames::update_frame(world, ctx.uid, &info);
    if result.is_ok() {
        let notify = HomePictureFrameInfoNotify {
            picture_frame_info_list: crate::frames::frame_list(world),
            ..HomePictureFrameInfoNotify::default()
        };
        send(world, Recipient::World { except: None }, notify);
    }
    HomeUpdatePictureFrameInfoRsp {
        picture_frame_info: Some(info),
        retcode: retcode(result),
        ..HomeUpdatePictureFrameInfoRsp::default()
    }
}

/// Official `onHomeGetGroupRecordReq`: the group's record, if kept, and its type.
pub(crate) fn on_get_group_record(
    world: &mut World,
    _: &HandlerCtx,
    req: HomeGetGroupRecordReq,
) -> HomeGetGroupRecordRsp {
    let Some(root) = home_root(world) else {
        return HomeGetGroupRecordRsp {
            retcode: Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD.0,
            ..HomeGetGroupRecordRsp::default()
        };
    };

    let group = GroupId(req.group_id);
    let data = world.resource::<GameData>().0.clone();
    let record_type = crate::groups::record_type(data.home(), group);
    let records = world.get::<HomeGroupRecords>(root);
    let record = records.and_then(|records| records.0.get(&group));

    HomeGetGroupRecordRsp {
        group_record: record.map(|record| to_client(group, record)),
        record_type: record_type as u32,
        ..HomeGetGroupRecordRsp::default()
    }
}

/// Official `onHomeClearGroupRecordReq`: the owner's only.
pub(crate) fn on_clear_group_record(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeClearGroupRecordReq,
) -> HomeClearGroupRecordRsp {
    let root = home_root(world).filter(|_| role(world, ctx.uid) == HomeRole::Owner);
    let result = root.ok_or(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    if let Ok(root) = result
        && let Some(mut records) = world.get_mut::<HomeGroupRecords>(root)
    {
        records.0.remove(&GroupId(req.group_id));
    }

    HomeClearGroupRecordRsp {
        group_id: req.group_id,
        retcode: retcode(result),
        ..HomeClearGroupRecordRsp::default()
    }
}

pub(crate) fn on_summon_event(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeAvatarSummonEventReq,
) -> HomeAvatarSummonEventRsp {
    let avatar = AvatarId(req.avatar_id);
    let result = crate::summon::summon(world, ctx.uid, avatar, req.suit_id, req.guid);
    HomeAvatarSummonEventRsp {
        event_id: result.unwrap_or_default(),
        retcode: retcode(result),
        ..HomeAvatarSummonEventRsp::default()
    }
}

pub(crate) fn on_summon_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeAvatarSummonFinishReq,
) -> HomeAvatarSummonFinishRsp {
    let result = crate::summon::finish(world, ctx.uid, req.event_id);
    HomeAvatarSummonFinishRsp {
        event_id: if result.is_ok() { req.event_id } else { 0 },
        retcode: retcode(result),
        ..HomeAvatarSummonFinishRsp::default()
    }
}

/// This crate's part of official `notifyHomeDataAftereSceneInitFinish`, for the seam's handler.
pub fn notify_after_init(world: &mut World, uid: Uid) {
    crate::summon::notify_after_init(world, uid);
    let plants = HomePlantInfoNotify {
        field_list: crate::plant::field_list(world),
        ..HomePlantInfoNotify::default()
    };
    let fish = crate::fish::info_notify(world);
    let point_fish = crate::fish::point_info_notify(world);
    let custom = crate::frames::custom_info(world);
    let frames = HomePictureFrameInfoNotify {
        picture_frame_info_list: crate::frames::frame_list(world),
        ..HomePictureFrameInfoNotify::default()
    };
    send(world, Recipient::Player(uid), plants);
    send(world, Recipient::Player(uid), fish);
    send(world, Recipient::Player(uid), point_fish);
    crate::marks::send_mark_points(world, Recipient::Player(uid));
    send(world, Recipient::Player(uid), custom);
    send(world, Recipient::Player(uid), frames);
}

/// Official `notifyFieldData`: the changed field to everyone in the home.
pub fn notify_field(world: &mut World, field_guid: u32) {
    let field = crate::plant::field_list(world)
        .into_iter()
        .find(|field| field.field_guid == field_guid);
    let notify = HomePlantFieldNotify {
        field,
        ..HomePlantFieldNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);
}

fn retcode<T>(result: Result<T, Retcode>) -> i32 {
    result.err().unwrap_or(Retcode::SUCC).0
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::home_group_record::Detail;
    use open_shen_proto::game::{
        HomeBasicInfoNotify, HomeCustomFurnitureInfoNotify, HomeFishFarmingInfoNotify,
        HomeGroupPlayerInfo, HomeMarkPointNotify, HomeScenePointFishFarmingInfoNotify,
        OnlinePlayerInfo,
    };

    use super::*;
    use crate::records::{GroupRecord, StakePlay};
    use crate::testing::{GUEST, OWNER, STAKE_GROUP};

    #[test]
    fn after_init_sends_plants_pond_and_scene_point_fish_marks_custom_furniture_then_frames() {
        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();

        notify_after_init(&mut world, OWNER);

        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent.len(), 6);
        assert!(
            sent.iter()
                .all(|entry| entry.to == Recipient::Player(OWNER))
        );
        assert!(HomePlantInfoNotify::try_from(sent[0].packet.clone()).is_ok());
        assert!(HomeFishFarmingInfoNotify::try_from(sent[1].packet.clone()).is_ok());
        let points = HomeScenePointFishFarmingInfoNotify::try_from(sent[2].packet.clone());
        assert!(points.is_ok());
        assert!(HomeMarkPointNotify::try_from(sent[3].packet.clone()).is_ok());
        assert!(HomeCustomFurnitureInfoNotify::try_from(sent[4].packet.clone()).is_ok());
        assert!(HomePictureFrameInfoNotify::try_from(sent[5].packet.clone()).is_ok());
    }

    fn ctx(world: &World, uid: Uid) -> HandlerCtx {
        HandlerCtx {
            uid,
            player: world.resource::<PlayerIndex>().get(uid).unwrap(),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        }
    }

    fn big_world() -> World {
        let mut world = World::new();
        world.insert_resource(WorldOwner {
            uid: OWNER,
            kind: WorldKind::Big,
        });
        world.init_resource::<PlayerIndex>();
        world.init_resource::<GuidIndex>();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        spawn_player(&mut world, OWNER).unwrap();
        world
    }

    #[test]
    fn a_basic_info_request_is_answered_to_the_asker_in_a_home_only() {
        let mut home = crate::testing::world();
        spawn_player(&mut home, GUEST).unwrap();
        let mut big = big_world();
        let (guest, owner) = (ctx(&home, GUEST), ctx(&big, OWNER));

        on_get_basic_info(&mut home, &guest, HomeGetBasicInfoReq::default());
        on_get_basic_info(&mut big, &owner, HomeGetBasicInfoReq::default());

        let [out] = home.resource_mut::<Outbox>().take().try_into().unwrap();
        assert_eq!(out.to, Recipient::Player(GUEST));
        let info = HomeBasicInfoNotify::try_from(out.packet).unwrap();
        assert_eq!(info.basic_info.unwrap().home_owner_uid, OWNER.0);
        assert!(big.resource_mut::<Outbox>().take().is_empty());
    }

    #[test]
    fn a_group_record_request_outside_a_home_world_is_refused() {
        let mut world = big_world();
        let ctx = ctx(&world, OWNER);
        let get = HomeGetGroupRecordReq {
            group_id: 7,
            ..HomeGetGroupRecordReq::default()
        };
        let clear = HomeClearGroupRecordReq {
            group_id: 7,
            ..HomeClearGroupRecordReq::default()
        };

        let got = on_get_group_record(&mut world, &ctx, get);
        let cleared = on_clear_group_record(&mut world, &ctx, clear);

        let refused = Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD.0;
        assert_eq!((got.retcode, cleared.retcode), (refused, refused));
        assert_eq!(cleared.group_id, 7);
    }

    #[test]
    fn a_home_answers_no_group_record_of_type_none() {
        let mut world = crate::testing::world();
        spawn_player(&mut world, GUEST).unwrap();
        let ctx = ctx(&world, GUEST);
        let req = HomeGetGroupRecordReq {
            group_id: 7,
            ..HomeGetGroupRecordReq::default()
        };

        let rsp = on_get_group_record(&mut world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.group_record, rsp.record_type), (None, 0));
    }

    /// A bare home world holding one stake play of the owner on `STAKE_GROUP`.
    fn recorded_world() -> World {
        let mut world = crate::testing::world();
        let root = home_root(&world).unwrap();
        let play = StakePlay {
            timestamp_s: 1_700_000_000,
            players: vec![HomeGroupPlayerInfo {
                uid: OWNER.0,
                ..HomeGroupPlayerInfo::default()
            }],
        };
        let records = [(STAKE_GROUP, GroupRecord::Stake([play].into()))];
        world
            .entity_mut(root)
            .insert(HomeGroupRecords(records.into()));
        world
    }

    #[test]
    fn a_get_answers_the_groups_record_and_type() {
        let mut world = recorded_world();
        spawn_player(&mut world, GUEST).unwrap();
        let ctx = ctx(&world, GUEST);
        let req = HomeGetGroupRecordReq {
            group_id: STAKE_GROUP.0,
            ..HomeGetGroupRecordReq::default()
        };

        let rsp = on_get_group_record(&mut world, &ctx, req);

        assert_eq!((rsp.retcode, rsp.record_type), (Retcode::SUCC.0, 3));
        let record = rsp.group_record.unwrap();
        assert_eq!(record.group_id, STAKE_GROUP.0);
        let Some(Detail::StakePlayInfo(stake)) = record.detail else {
            panic!("a stake record");
        };
        let play = &stake.record_list[0];
        assert_eq!(
            (play.timestamp, play.engaged_player_info_list[0].uid),
            (1_700_000_000, 1)
        );
    }

    #[test]
    fn only_the_owner_clears_a_group_record() {
        let mut world = recorded_world();
        spawn_player(&mut world, OWNER).unwrap();
        spawn_player(&mut world, GUEST).unwrap();
        let req = HomeClearGroupRecordReq {
            group_id: STAKE_GROUP.0,
            ..HomeClearGroupRecordReq::default()
        };
        let (guest, owner) = (ctx(&world, GUEST), ctx(&world, OWNER));

        let guest = on_clear_group_record(&mut world, &guest, req.clone());
        let kept = records_of(&world).len();
        let owner = on_clear_group_record(&mut world, &owner, req);

        let refused = Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD.0;
        assert_eq!((guest.retcode, guest.group_id), (refused, STAKE_GROUP.0));
        assert_eq!(
            (owner.retcode, owner.group_id),
            (Retcode::SUCC.0, STAKE_GROUP.0)
        );
        assert_eq!((kept, records_of(&world).len()), (1, 0));
    }

    fn records_of(world: &World) -> &BTreeMap<GroupId, GroupRecord> {
        let root = home_root(world).unwrap();
        &world.get::<HomeGroupRecords>(root).unwrap().0
    }

    fn carded(world: &mut World, uid: Uid, nickname: &str) {
        let player = world
            .resource::<PlayerIndex>()
            .get(uid)
            .unwrap_or_else(|| spawn_player(world, uid).unwrap());
        let card = OnlinePlayerInfo {
            uid: uid.0,
            nickname: nickname.to_owned(),
            ..OnlinePlayerInfo::default()
        };
        world.entity_mut(player).insert(PlayerCard(card));
    }

    #[test]
    fn the_owners_online_status_lists_each_visitor_but_not_the_owner() {
        let mut world = crate::testing::world();
        carded(&mut world, OWNER, "owner");
        carded(&mut world, GUEST, "guest");
        let ctx = ctx(&world, OWNER);

        let rsp = on_get_online_status(&mut world, &ctx, HomeGetOnlineStatusReq::default());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let listed: Vec<_> = rsp
            .player_info_list
            .iter()
            .map(|info| (info.uid, info.nickname.as_str()))
            .collect();
        assert_eq!(listed, [(GUEST.0, "guest")]);
    }

    #[test]
    fn online_status_outside_the_askers_own_home_lists_nobody() {
        let mut home = crate::testing::world();
        carded(&mut home, OWNER, "owner");
        carded(&mut home, GUEST, "guest");
        let mut big = big_world();
        carded(&mut big, GUEST, "guest");
        let (visitor, owner) = (ctx(&home, GUEST), ctx(&big, OWNER));

        let in_home = on_get_online_status(&mut home, &visitor, HomeGetOnlineStatusReq::default());
        let in_big = on_get_online_status(&mut big, &owner, HomeGetOnlineStatusReq::default());

        for rsp in [in_home, in_big] {
            assert_eq!(rsp.retcode, Retcode::SUCC.0);
            assert!(rsp.player_info_list.is_empty());
        }
    }

    #[test]
    fn a_kick_outside_a_home_world_is_refused() {
        let mut world = World::new();
        world.insert_resource(WorldOwner {
            uid: OWNER,
            kind: WorldKind::Big,
        });
        world.init_resource::<PlayerIndex>();
        world.init_resource::<GuidIndex>();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        spawn_player(&mut world, GUEST).unwrap();
        let req = HomeKickPlayerReq {
            is_kick_all: true,
            ..HomeKickPlayerReq::default()
        };

        assert_eq!(
            kick(&mut world, OWNER, &req),
            Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)
        );
        assert!(world.resource::<Outbox>().is_empty());
    }
}
