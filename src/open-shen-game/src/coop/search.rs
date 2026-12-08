//! The co-op screen: its world info, and the player search and online list from multi.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::{HandlerCtx, Outbox, PlayerIndex, Registrar, World};
use open_shen_proto::Command;
use open_shen_proto::game::get_online_player_info_req::PlayerId;
use open_shen_proto::game::{
    GetOnlinePlayerInfoReq, GetOnlinePlayerInfoRsp, GetOnlinePlayerListReq, GetOnlinePlayerListRsp,
    GetWorldMpInfoReq, GetWorldMpInfoRsp, MpSettingType, OnlinePlayerInfo, ProfilePicture,
};
use open_shen_protobuf::Message;
use open_shen_transport::PartitionRpc;
use open_shen_transport::catalogue::multi;
use open_shen_transport::proto::{
    GetMpStatusListReq, GetMpStatusListRsp, GetMpStatusReq, GetMpStatusRsp, MpListingBin,
    MpSettingKind,
};
use open_shen_types::{Retcode, Uid};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::warn;

use super::judge::{mp_block_end, quit_mp_valid_time};
use crate::multi::ServerCalls;
use crate::multi::mp::blacklist;

static FAILURES: AtomicU32 = AtomicU32::new(0);

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_world_info);
    r.on_notify(on_info);
    r.on_notify(on_list);
}

fn on_world_info(world: &mut World, ctx: &HandlerCtx, _: GetWorldMpInfoReq) -> GetWorldMpInfoRsp {
    GetWorldMpInfoRsp {
        is_in_mp_mode: world.resource::<WorldState>().mode == WorldMode::Multi,
        quit_mp_valid_time: quit_mp_valid_time(world, ctx.uid),
        ..GetWorldMpInfoRsp::default()
    }
}

fn on_info(world: &mut World, ctx: &HandlerCtx, req: GetOnlinePlayerInfoReq) {
    if let Some(end) = mp_block_end(world, ctx.player) {
        let rsp = GetOnlinePlayerInfoRsp {
            retcode: Retcode::MP_IS_BLOCK.0,
            param: end,
            ..GetOnlinePlayerInfoRsp::default()
        };
        return world.resource_mut::<Outbox>().respond(ctx, rsp);
    }

    let target = match wanted(&req) {
        Ok(target) => target,
        Err(retcode) => {
            let rsp = GetOnlinePlayerInfoRsp {
                retcode: retcode.0,
                ..GetOnlinePlayerInfoRsp::default()
            };
            return world.resource_mut::<Outbox>().respond(ctx, rsp);
        }
    };

    let request = GetMpStatusReq { uid: target.0, ..GetMpStatusReq::default() };
    let answer = move |reply| info_rsp(target, reply);
    ask(world, ctx, &multi::MP_STATUS_GET, request, answer);
}

fn on_list(world: &mut World, ctx: &HandlerCtx, _: GetOnlinePlayerListReq) {
    if let Some(end) = mp_block_end(world, ctx.player) {
        let rsp = GetOnlinePlayerListRsp {
            retcode: Retcode::MP_IS_BLOCK.0,
            param: end,
            ..GetOnlinePlayerListRsp::default()
        };
        return world.resource_mut::<Outbox>().respond(ctx, rsp);
    }

    let request = GetMpStatusListReq {
        viewer: ctx.uid.0,
        blacklist: blacklist(world, ctx.player),
        ..GetMpStatusListReq::default()
    };
    ask(world, ctx, &multi::MP_STATUS_LIST, request, list_rsp);
}

/// Asks multi's directory, then answers `ctx` with what `answer` makes of the reply.
fn ask<Q, R, P>(
    world: &mut World,
    ctx: &HandlerCtx,
    rpc: &'static PartitionRpc<Q, R>,
    request: Q,
    answer: impl FnOnce(Result<R, String>) -> P + Send + 'static,
) where
    Q: Message + Send + Sync + 'static,
    R: Message + Send + 'static,
    P: Command,
{
    let Some(calls) = world.get_resource::<ServerCalls>().cloned() else {
        let rsp = answer(Err("this world has no multi calls".to_owned()));
        return world.resource_mut::<Outbox>().respond(ctx, rsp);
    };

    let ctx = *ctx;
    let sender = calls.clone();
    calls.spawn_then(
        async move { sender.request_region(ctx.uid, rpc, &request).await },
        move |cx, reply| {
            if let Err(error) = &reply {
                let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
                if count == 1 || count.is_power_of_two() {
                    warn!("co-op directory call failed ({count} so far): {error}");
                }
            }
            if cx.world.resource::<PlayerIndex>().get(ctx.uid) != Some(ctx.player) {
                return;
            }

            let rsp = answer(reply);
            cx.world.resource_mut::<Outbox>().respond(&ctx, rsp);
        },
    );
}

/// The uid to look up, or the retcode for an id kind the directory cannot search.
fn wanted(req: &GetOnlinePlayerInfoReq) -> Result<Uid, Retcode> {
    match &req.player_id {
        // The directory holds no PSN or online ids, so a lookup by either never finds anyone.
        Some(PlayerId::PsnId(_)) => Err(Retcode::PSN_ID_NOT_FOUND),
        Some(PlayerId::OnlineId(id)) if id.trim().is_empty() => Err(Retcode::ONLINE_ID_NOT_FOUND),
        Some(PlayerId::OnlineId(_)) => Err(Retcode::ONLINE_ID_NOT_EXISTS),
        Some(PlayerId::TargetUid(0)) => Err(Retcode::UID_NOT_EXIST),
        Some(PlayerId::TargetUid(uid)) => Ok(Uid(*uid)),
        None => Err(Retcode::FAIL),
    }
}

fn info_rsp(target: Uid, reply: Result<GetMpStatusRsp, String>) -> GetOnlinePlayerInfoRsp {
    let rsp = GetOnlinePlayerInfoRsp {
        target_uid: target.0,
        retcode: Retcode::FAIL.0,
        ..GetOnlinePlayerInfoRsp::default()
    };

    let Ok(reply) = reply else {
        return rsp;
    };

    if reply.retcode != Retcode::SUCC.0 {
        return GetOnlinePlayerInfoRsp { retcode: reply.retcode, ..rsp };
    }

    let Some(listing) = &reply.listing else {
        return rsp;
    };

    GetOnlinePlayerInfoRsp {
        target_player_info: Some(card(listing, reply.host.as_ref())),
        retcode: Retcode::SUCC.0,
        ..rsp
    }
}

fn list_rsp(reply: Result<GetMpStatusListRsp, String>) -> GetOnlinePlayerListRsp {
    let Ok(reply) = reply else {
        return GetOnlinePlayerListRsp {
            retcode: Retcode::FAIL.0,
            ..GetOnlinePlayerListRsp::default()
        };
    };

    GetOnlinePlayerListRsp {
        player_info_list: reply
            .listings
            .iter()
            .map(|listing| card(listing, None))
            .collect(),
        retcode: reply.retcode,
        ..GetOnlinePlayerListRsp::default()
    }
}

/// `host` is the listed guest's host, whose guests count toward the guest's world.
fn card(listing: &MpListingBin, host: Option<&MpListingBin>) -> OnlinePlayerInfo {
    let players = match (listing.host_uid, host) {
        (0, _) => 1 + listing.guests.len(),
        (_, Some(host)) => 1 + host.guests.len(),
        (_, None) => 0,
    };

    let mp_setting_type = match listing.setting {
        MpSettingKind::FREE => MpSettingType::ENTER_FREELY,
        MpSettingKind::ASK => MpSettingType::ENTER_AFTER_APPLY,
        _ => MpSettingType::NO_ENTER,
    };

    let picture = ProfilePicture {
        avatar_id: listing.head_avatar_id,
        costume_id: listing.head_costume_id,
        picture_id: listing.head_picture_id,
        ..ProfilePicture::default()
    };

    OnlinePlayerInfo {
        uid: listing.uid,
        nickname: listing.nickname.clone(),
        player_level: listing.level,
        avatar_id: listing.head_avatar_id,
        mp_setting_type,
        cur_player_num_in_world: u32::try_from(players).unwrap_or(u32::MAX),
        world_level: listing.world_level,
        name_card_id: listing.name_card_id,
        blacklist_uid_list: listing.blacklist.clone(),
        signature: listing.signature.clone(),
        profile_picture: Some(picture),
        ..OnlinePlayerInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::ClientSeq;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::coop::judge::MpBlock;
    use crate::coop::testing::{self, GUEST, HOST};

    fn by(id: PlayerId) -> GetOnlinePlayerInfoReq {
        GetOnlinePlayerInfoReq {
            player_id: Some(id),
            ..GetOnlinePlayerInfoReq::default()
        }
    }

    fn listed(uid: u32) -> MpListingBin {
        MpListingBin {
            uid,
            nickname: format!("p{uid}"),
            level: 45,
            world_level: 6,
            head_avatar_id: 10000046,
            head_costume_id: 204101,
            head_picture_id: 3000,
            name_card_id: 210001,
            signature: "hi".to_owned(),
            setting: MpSettingKind::ASK,
            blacklist: vec![7],
            ..MpListingBin::default()
        }
    }

    #[test]
    fn a_zero_target_uid_answers_uid_not_exist() {
        let req = by(PlayerId::TargetUid(0));
        assert_eq!(wanted(&req), Err(Retcode::UID_NOT_EXIST));
    }

    #[test]
    fn a_blank_online_id_answers_online_id_not_found() {
        let req = by(PlayerId::OnlineId("  ".to_owned()));
        assert_eq!(wanted(&req), Err(Retcode::ONLINE_ID_NOT_FOUND));
    }

    #[test]
    fn an_online_id_answers_online_id_not_exists() {
        let req = by(PlayerId::OnlineId("someone".to_owned()));
        assert_eq!(wanted(&req), Err(Retcode::ONLINE_ID_NOT_EXISTS));
    }

    #[test]
    fn a_psn_id_answers_psn_id_not_found() {
        for id in ["", "someone"] {
            let req = by(PlayerId::PsnId(id.to_owned()));
            assert_eq!(wanted(&req), Err(Retcode::PSN_ID_NOT_FOUND));
        }
    }

    #[test]
    fn no_player_id_answers_fail() {
        let req = GetOnlinePlayerInfoReq::default();
        assert_eq!(wanted(&req), Err(Retcode::FAIL));
    }

    #[test]
    fn a_target_uid_is_searched() {
        let req = by(PlayerId::TargetUid(20001));
        assert_eq!(wanted(&req), Ok(Uid(20001)));
    }

    #[test]
    fn an_unlisted_target_answers_player_not_online() {
        let reply = GetMpStatusRsp {
            retcode: Retcode::PLAYER_NOT_ONLINE.0,
            ..GetMpStatusRsp::default()
        };

        let rsp = info_rsp(Uid(20001), Ok(reply));
        assert_eq!(Retcode(rsp.retcode), Retcode::PLAYER_NOT_ONLINE);
        assert_eq!(rsp.target_uid, 20001);
        assert!(rsp.target_player_info.is_none());
    }

    #[test]
    fn an_unreachable_multi_answers_fail() {
        let rsp = info_rsp(Uid(20001), Err("no multi".to_owned()));
        assert_eq!(Retcode(rsp.retcode), Retcode::FAIL);

        let rsp = list_rsp(Err("no multi".to_owned()));
        assert_eq!(Retcode(rsp.retcode), Retcode::FAIL);
        assert!(rsp.player_info_list.is_empty());
    }

    #[test]
    fn a_listed_target_answers_its_card() {
        let reply = GetMpStatusRsp {
            listing: Some(listed(20001)),
            ..GetMpStatusRsp::default()
        };

        let rsp = info_rsp(Uid(20001), Ok(reply));
        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(rsp.target_uid, 20001);
        assert_eq!(rsp.target_player_info.unwrap().uid, 20001);
    }

    #[test]
    fn a_card_carries_the_listing_profile() {
        let card = card(&listed(20001), None);

        assert_eq!(card.uid, 20001);
        assert_eq!(card.nickname, "p20001");
        assert_eq!(card.player_level, 45);
        assert_eq!(card.world_level, 6);
        assert_eq!(card.avatar_id, 10000046);
        assert_eq!(card.mp_setting_type, MpSettingType::ENTER_AFTER_APPLY);
        assert_eq!(card.name_card_id, 210001);
        assert_eq!(card.signature, "hi");
        assert_eq!(card.blacklist_uid_list, [7]);
        let picture = ProfilePicture {
            avatar_id: 10000046,
            costume_id: 204101,
            picture_id: 3000,
            ..ProfilePicture::default()
        };

        assert_eq!(card.profile_picture, Some(picture));
    }

    #[test]
    fn a_cards_world_count_follows_the_role() {
        assert_eq!(card(&listed(1), None).cur_player_num_in_world, 1);

        let mut host = listed(1);
        host.guests = vec![2, 3];
        assert_eq!(card(&host, None).cur_player_num_in_world, 3);

        let mut guest = listed(2);
        guest.host_uid = 1;
        assert_eq!(card(&guest, Some(&host)).cur_player_num_in_world, 3);
        assert_eq!(card(&guest, None).cur_player_num_in_world, 0);
    }

    #[test]
    fn the_list_answers_one_card_per_listing() {
        let reply = GetMpStatusListRsp {
            listings: vec![listed(1), listed(2)],
            ..GetMpStatusListRsp::default()
        };

        let rsp = list_rsp(Ok(reply));
        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        let uids: Vec<u32> = rsp.player_info_list.iter().map(|card| card.uid).collect();
        assert_eq!(uids, [1, 2]);
    }

    #[test]
    fn a_blocked_player_is_answered_its_block_end_without_a_search() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let end = u32::try_from(testing::NOW.as_secs()).unwrap() + 60;
        world.entity_mut(host).insert(MpBlock(end));
        let ctx = HandlerCtx {
            uid: HOST,
            player: host,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        testing::sent(&mut world);

        on_info(&mut world, &ctx, by(PlayerId::TargetUid(0)));
        on_list(&mut world, &ctx, GetOnlinePlayerListReq::default());

        let answered: Vec<(i32, u32)> = testing::sent(&mut world)
            .into_iter()
            .filter_map(|(_, packet)| match packet {
                open_shen_proto::Packet::GetOnlinePlayerInfoRsp(rsp) => {
                    Some((rsp.retcode, rsp.param))
                }
                open_shen_proto::Packet::GetOnlinePlayerListRsp(rsp) => {
                    Some((rsp.retcode, rsp.param))
                }
                _ => None,
            })
            .collect();
        let blocked = (Retcode::MP_IS_BLOCK.0, end);
        assert_eq!(answered, [blocked, blocked]);
    }

    #[test]
    fn the_world_info_answers_whether_the_world_is_in_co_op() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let ctx = HandlerCtx {
            uid: HOST,
            player: host,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let alone = on_world_info(&mut world, &ctx, GetWorldMpInfoReq::default());
        assert!(!alone.is_in_mp_mode);
        assert_eq!(Retcode(alone.retcode), Retcode::SUCC);

        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        set_mode(&mut world, WorldMode::Multi);
        let hosting = on_world_info(&mut world, &ctx, GetWorldMpInfoReq::default());
        assert!(hosting.is_in_mp_mode);
        assert_eq!(hosting.quit_mp_valid_time, 0);
    }
}
