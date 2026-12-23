//! Friends, requests, the blacklist and remarks: multi holds them, the cache mirrors the uids.

pub mod cache;

use open_shen_common::Utf8Refusal;
use open_shen_common::proto::PlayerBrief;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::beyond_player_info::{Detail, OnlineState};
use open_shen_proto::game::{
    AddBlacklistReq, AddBlacklistRsp, AddFriendNotify, AskAddFriendNotify, AskAddFriendReq,
    AskAddFriendRsp, BeyondPlayerInfo, BydPlayerDetailOnlineInfo, DealAddFriendReq,
    DealAddFriendResultType, DealAddFriendRsp, DeleteFriendNotify, DeleteFriendReq,
    DeleteFriendRsp, FriendBrief, FriendOnlineState, GetBeyondPlayerInfoReq,
    GetBeyondPlayerInfoRsp, GetBeyondPlayerSocialInfoReq, GetBeyondPlayerSocialInfoRsp,
    GetPlayerAskFriendListReq, GetPlayerAskFriendListRsp, GetPlayerBlacklistReq,
    GetPlayerBlacklistRsp, GetPlayerFriendListReq, GetPlayerFriendListRsp,
    GetRecentMpPlayerListReq, GetRecentMpPlayerListRsp, PlayerReportReq, PlayerReportRsp,
    ProfilePicture, RemoveBlacklistReq, RemoveBlacklistRsp, SetFriendRemarkNameReq,
    SetFriendRemarkNameRsp,
};
use open_shen_types::{Retcode, Uid};
use tracing::{debug, info};

use crate::call::{self, BriefEntry, BriefPurpose, Deal, SocialReply, SocialRequest};
use crate::chat::contact::{ContactProfile, SERVER_CONTACT_UID};
use crate::friends::cache::CacheState;
use crate::profile::{bare_brief, friend_brief};

/// Agent pick until the 7.2 client's remark field shows its own limit.
pub const MAX_REMARK_CHARS: usize = 20;

/// Refreshes the cache first, so each of the client's polls also heals a missed push.
pub(crate) fn on_get_friend_list(world: &mut World, ctx: &HandlerCtx, _: GetPlayerFriendListReq) {
    cache::fetch(world, ctx.player, Some(*ctx));
}

/// A failed fetch keeps a `Ready` cache.
///
/// One that raced an edit or push is fetched again.
pub(crate) fn on_record(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    generation: u64,
    reply: Result<SocialReply, Retcode>,
) {
    let record = call::expect(reply, |reply| match reply {
        SocialReply::Record(record) => Some(record),
        _ => None,
    });

    let mut cache = cache::cache_mut(world, player);
    match record {
        Ok(_) if cache.generation != generation => {
            return cache::fetch(world, player, ctx);
        }
        Ok(record) => cache.fill(record),
        Err(retcode) => {
            debug!("social record fetch failed with retcode {}", retcode.0);
            if cache.state != CacheState::Ready {
                cache.state = CacheState::Failed;
            }
        }
    }

    let ready = cache.state == CacheState::Ready;
    let uids: Vec<Uid> = cache.friends.union(&cache.asks).copied().collect();

    let Some(ctx) = ctx else {
        return;
    };

    if !ready || uids.is_empty() {
        return respond_friend_list(world, &ctx, Vec::new());
    }

    let request = SocialRequest::Briefs { uids, purpose: BriefPurpose::FriendList };
    call::call(world, &ctx, request);
}

pub(crate) fn on_friend_briefs(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    entries: Result<Vec<BriefEntry>, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };

    let entries = entries.unwrap_or_else(|retcode| {
        debug!("friend list briefs failed with retcode {}", retcode.0);
        Vec::new()
    });

    let asks = world
        .get::<cache::SocialCache>(player)
        .map(|cache| cache.asks.clone())
        .unwrap_or_default();
    let entries = entries
        .into_iter()
        .filter(|entry| entry.friend || asks.contains(&Uid(entry.brief.uid)))
        .collect();

    respond_friend_list(world, &ctx, entries);
}

/// The contact first, then friends.
///
/// Without multi the contact alone, so the console still works.
fn respond_friend_list(world: &mut World, ctx: &HandlerCtx, entries: Vec<BriefEntry>) {
    let mut rsp = GetPlayerFriendListRsp {
        friend_list: world
            .get_resource::<ContactProfile>()
            .map(contact_brief)
            .into_iter()
            .collect(),
        ..GetPlayerFriendListRsp::default()
    };

    for entry in entries {
        let brief = friend_brief(world, &entry.brief, entry.online, &entry.remark);
        if entry.friend {
            rsp.friend_list.push(brief);
        } else {
            rsp.ask_friend_list.push(brief);
        }
    }

    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// The cached askers' briefs.
///
/// `SVR_ERROR` until the cache is `Ready`.
pub(crate) fn on_get_ask_friend_list(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetPlayerAskFriendListReq,
) {
    let Some(ready) = cache::ready(world, ctx.player) else {
        cache::retry(world, ctx.player);
        return on_ask_briefs(world, ctx.player, Some(*ctx), Err(Retcode::SVR_ERROR));
    };

    let uids: Vec<Uid> = ready.asks.iter().copied().collect();
    if uids.is_empty() {
        return on_ask_briefs(world, ctx.player, Some(*ctx), Ok(Vec::new()));
    }

    let request = SocialRequest::Briefs { uids, purpose: BriefPurpose::AskList };
    call::call(world, ctx, request);
}

/// Multi's retcode is forwarded.
pub(crate) fn on_ask_briefs(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    entries: Result<Vec<BriefEntry>, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let rsp = match entries {
        Ok(entries) => GetPlayerAskFriendListRsp {
            ask_friend_list: ask_briefs(world, player, &entries),
            ..GetPlayerAskFriendListRsp::default()
        },
        Err(retcode) => GetPlayerAskFriendListRsp {
            retcode: retcode.0,
            ..GetPlayerAskFriendListRsp::default()
        },
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// An ask dealt with while the briefs were in flight is left out.
fn ask_briefs(world: &World, player: Entity, entries: &[BriefEntry]) -> Vec<FriendBrief> {
    let Some(cache) = world.get::<cache::SocialCache>(player) else {
        return Vec::new();
    };
    let asking = |entry: &&BriefEntry| cache.asks.contains(&Uid(entry.brief.uid));

    entries
        .iter()
        .filter(asking)
        .map(|entry| friend_brief(world, &entry.brief, entry.online, &entry.remark))
        .collect()
}

pub(crate) fn on_ask_add_friend(world: &mut World, ctx: &HandlerCtx, req: AskAddFriendReq) {
    let target = Uid(req.target_uid);
    if let Err(retcode) = check_ask(world, ctx, target) {
        return on_asked(world, Some(*ctx), target, Err(retcode));
    }
    call::call(world, ctx, SocialRequest::Ask { to: target });
}

fn check_ask(world: &World, ctx: &HandlerCtx, target: Uid) -> Result<(), Retcode> {
    if target == ctx.uid {
        return Err(Retcode::CANNOT_ADD_SELF_FRIEND);
    }

    if target == SERVER_CONTACT_UID {
        return Err(Retcode::CANNOT_ADD_TARGET_FRIEND);
    }

    let Some(cache) = cache::ready(world, ctx.player) else {
        return Ok(());
    };

    if cache.friends.contains(&target) {
        return Err(Retcode::PLAYER_ALREADY_IS_FRIEND);
    }

    if cache.blacklist.contains(&target) {
        return Err(Retcode::BLACKLIST_PLAYER_CANNOT_ADD_FRIEND);
    }

    Ok(())
}

pub(crate) fn on_asked(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    to: Uid,
    reply: Result<SocialReply, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let rsp = AskAddFriendRsp {
        target_uid: to.0,
        retcode: retcode_of(call::done(reply)),
        ..AskAddFriendRsp::default()
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

pub(crate) fn on_deal_add_friend(world: &mut World, ctx: &HandlerCtx, req: DealAddFriendReq) {
    let deal = if req.deal_add_friend_result == DealAddFriendResultType::ACCEPT {
        Deal::Accept
    } else {
        Deal::Reject
    };
    let from = Uid(req.target_uid);
    call::call(world, ctx, SocialRequest::Deal { from, deal });
}

/// The accepter gets `DealAddFriendRsp` alone, the asker gets the notify.
pub(crate) fn on_dealt(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    from: Uid,
    deal: Deal,
    reply: Result<SocialReply, Retcode>,
) {
    let dealt = call::done(reply);
    if dealt.is_ok() {
        let mut cache = cache::edit(world, player);
        cache.asks.remove(&from);
        if deal == Deal::Accept {
            cache.friends.insert(from);
        }
    }

    respond_deal(world, ctx, from, deal, dealt.err().unwrap_or(Retcode::SUCC));
}

fn respond_deal(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    from: Uid,
    deal: Deal,
    retcode: Retcode,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let result = match deal {
        Deal::Accept => DealAddFriendResultType::ACCEPT,
        Deal::Reject => DealAddFriendResultType::REJECT,
    };
    let rsp = DealAddFriendRsp {
        target_uid: from.0,
        deal_add_friend_result: result,
        retcode: retcode.0,
        ..DealAddFriendRsp::default()
    };

    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

pub(crate) fn on_delete_friend(world: &mut World, ctx: &HandlerCtx, req: DeleteFriendReq) {
    let other = Uid(req.target_uid);
    if other == SERVER_CONTACT_UID {
        return respond_delete(world, ctx, other, Retcode::CANNOT_ADD_TARGET_FRIEND);
    }
    call::call(world, ctx, SocialRequest::Delete { other });
}

pub(crate) fn on_deleted(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    other: Uid,
    reply: Result<SocialReply, Retcode>,
) {
    let deleted = call::done(reply);
    if deleted.is_ok() {
        cache::edit(world, player).friends.remove(&other);
    }

    if let Some(ctx) = ctx {
        respond_delete(world, &ctx, other, deleted.err().unwrap_or(Retcode::SUCC));
    }
}

fn respond_delete(world: &mut World, ctx: &HandlerCtx, other: Uid, retcode: Retcode) {
    let rsp = DeleteFriendRsp {
        target_uid: other.0,
        retcode: retcode.0,
        ..DeleteFriendRsp::default()
    };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

pub(crate) fn on_add_blacklist(world: &mut World, ctx: &HandlerCtx, req: AddBlacklistReq) {
    let other = Uid(req.target_uid);
    if other == SERVER_CONTACT_UID {
        return respond_block(world, Some(*ctx), Err(Retcode::CANNOT_ADD_TARGET_FRIEND));
    }
    call::call(world, ctx, SocialRequest::Block { other });
}

/// Multi ended any friendship and dropped the asks both ways, the brief fills the response.
pub(crate) fn on_blocked(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    other: Uid,
    reply: Result<SocialReply, Retcode>,
) {
    if let Err(retcode) = call::done(reply) {
        return respond_block(world, ctx, Err(retcode));
    }

    let mut cache = cache::edit(world, player);
    cache.friends.remove(&other);
    cache.asks.remove(&other);
    cache.blacklist.insert(other);

    let Some(ctx) = ctx else {
        return;
    };

    let request = SocialRequest::Briefs { uids: vec![other], purpose: BriefPurpose::Blocked };
    call::call(world, &ctx, request);
}

pub(crate) fn on_blocked_brief(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    uids: &[Uid],
    entries: Result<Vec<BriefEntry>, Retcode>,
) {
    let Some(&other) = uids.first() else {
        return;
    };
    respond_block(world, ctx, Ok(found_brief(world, other, entries)));
}

fn respond_block(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    blocked: Result<FriendBrief, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let rsp = match blocked {
        Ok(brief) => AddBlacklistRsp {
            target_friend_brief: Some(brief),
            ..AddBlacklistRsp::default()
        },
        Err(retcode) => AddBlacklistRsp { retcode: retcode.0, ..AddBlacklistRsp::default() },
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

pub(crate) fn on_remove_blacklist(world: &mut World, ctx: &HandlerCtx, req: RemoveBlacklistReq) {
    let other = Uid(req.target_uid);
    call::call(world, ctx, SocialRequest::Unblock { other });
}

pub(crate) fn on_unblocked(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    other: Uid,
    reply: Result<SocialReply, Retcode>,
) {
    let unblocked = call::done(reply);
    if unblocked.is_ok() {
        cache::edit(world, player).blacklist.remove(&other);
    }

    let Some(ctx) = ctx else {
        return;
    };

    let rsp = RemoveBlacklistRsp {
        target_uid: other.0,
        retcode: retcode_of(unblocked),
        ..RemoveBlacklistRsp::default()
    };

    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// Only this player's own requests change the blacklist, so a `Ready` cache's uids are current.
pub(crate) fn on_get_blacklist(world: &mut World, ctx: &HandlerCtx, _: GetPlayerBlacklistReq) {
    let Some(ready) = cache::ready(world, ctx.player) else {
        cache::retry(world, ctx.player);
        return on_blacklist_briefs(world, Some(*ctx), Err(Retcode::SVR_ERROR));
    };

    let uids: Vec<Uid> = ready.blacklist.iter().copied().collect();
    if uids.is_empty() {
        return on_blacklist_briefs(world, Some(*ctx), Ok(Vec::new()));
    }

    let request = SocialRequest::Briefs { uids, purpose: BriefPurpose::Blacklist };
    call::call(world, ctx, request);
}

pub(crate) fn on_blacklist_briefs(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    entries: Result<Vec<BriefEntry>, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let rsp = match entries {
        Ok(entries) => GetPlayerBlacklistRsp {
            blacklist: entries
                .iter()
                .map(|entry| friend_brief(world, &entry.brief, entry.online, ""))
                .collect(),
            ..GetPlayerBlacklistRsp::default()
        },
        Err(retcode) => GetPlayerBlacklistRsp {
            retcode: retcode.0,
            ..GetPlayerBlacklistRsp::default()
        },
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

pub(crate) fn on_set_remark(world: &mut World, ctx: &HandlerCtx, req: SetFriendRemarkNameReq) {
    let other = Uid(req.uid);
    let remark = req.remark_name.trim_ascii().to_owned();
    if let Err(retcode) = check_remark(world, ctx, other, &remark) {
        return on_remarked(world, Some(*ctx), other, remark, Err(retcode));
    }

    call::call(world, ctx, SocialRequest::Remark { other, remark });
}

/// Checks run in this order: self, then the remark's UTF-8 length, then friendship.
fn check_remark(world: &World, ctx: &HandlerCtx, other: Uid, remark: &str) -> Result<(), Retcode> {
    if other == ctx.uid {
        return Err(Retcode::FAIL);
    }

    if let Err(refusal) = open_shen_common::check_utf8_len(remark, MAX_REMARK_CHARS) {
        return Err(match refusal {
            Utf8Refusal::Unsupported => Retcode::REMARK_UTF8_ERROR,
            Utf8Refusal::TooLong => Retcode::REMARK_TOO_LONG,
        });
    }

    let cached = cache::ready(world, ctx.player);
    if cached.is_some_and(|cache| !cache.friends.contains(&other)) {
        return Err(Retcode::NOT_FRIEND);
    }

    Ok(())
}

/// `is_clear_remark` marks an emptied remark.
pub(crate) fn on_remarked(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    other: Uid,
    remark: String,
    reply: Result<SocialReply, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let rsp = SetFriendRemarkNameRsp {
        uid: other.0,
        is_clear_remark: remark.is_empty(),
        remark_name: remark,
        retcode: retcode_of(call::done(reply)),
        ..SetFriendRemarkNameRsp::default()
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// A pushed brief shows online: its player just acted.
pub(crate) fn on_asked_push(
    world: &mut World,
    player: Entity,
    from: Uid,
    brief: Option<PlayerBrief>,
) {
    cache::edit(world, player).asks.insert(from);
    let notify = AskAddFriendNotify {
        target_uid: from.0,
        target_friend_brief: Some(pushed_brief(world, from, brief)),
        ..AskAddFriendNotify::default()
    };
    send_to(world, player, notify);
}

pub(crate) fn on_added_push(
    world: &mut World,
    player: Entity,
    uid: Uid,
    brief: Option<PlayerBrief>,
) {
    let mut cache = cache::edit(world, player);
    cache.asks.remove(&uid);
    cache.friends.insert(uid);

    let notify = AddFriendNotify {
        target_uid: uid.0,
        target_friend_brief: Some(pushed_brief(world, uid, brief)),
        ..AddFriendNotify::default()
    };

    send_to(world, player, notify);
}

pub(crate) fn on_removed_push(world: &mut World, player: Entity, uid: Uid) {
    cache::edit(world, player).friends.remove(&uid);
    let notify = DeleteFriendNotify { target_uid: uid.0, ..DeleteFriendNotify::default() };
    send_to(world, player, notify);
}

pub(crate) fn on_get_recent_mp_players(
    _: &mut World,
    _: &HandlerCtx,
    _: GetRecentMpPlayerListReq,
) -> GetRecentMpPlayerListRsp {
    GetRecentMpPlayerListRsp::default()
}

/// The 7.2 friends list polls this every 2 s while open instead of asking for the list again.
pub(crate) fn on_get_beyond_player_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetBeyondPlayerInfoReq,
) {
    let request = SocialRequest::Briefs {
        uids: req.player_uid_list.into_iter().map(Uid).collect(),
        purpose: BriefPurpose::Online { reason: req.reason },
    };
    call::call(world, ctx, request);
}

pub(crate) fn on_online_briefs(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    uids: &[Uid],
    reason: u32,
    entries: Result<Vec<BriefEntry>, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let entries = entries.unwrap_or_else(|retcode| {
        debug!("online state briefs failed with retcode {}", retcode.0);
        Vec::new()
    });

    let rsp = GetBeyondPlayerInfoRsp {
        reason,
        player_info_list: online_states(uids, &entries),
        ..GetBeyondPlayerInfoRsp::default()
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// No Miliastra Wonderland data.
///
/// The client throws on an online row without a detail, so that one goes empty.
/// A uid multi left out stays out, so the client keeps its own.
fn online_states(uids: &[Uid], entries: &[BriefEntry]) -> Vec<BeyondPlayerInfo> {
    let online = |uid: Uid| {
        if uid == SERVER_CONTACT_UID {
            return Some(true);
        }
        let entry = entries.iter().find(|entry| entry.brief.uid == uid.0)?;

        Some(entry.online)
    };

    uids.iter()
        .filter_map(|&uid| {
            let (online_state, detail) = if online(uid)? {
                (OnlineState::ONLINE, Some(empty_detail()))
            } else {
                (OnlineState::OFFLINE, None)
            };
            Some(BeyondPlayerInfo {
                uid: uid.0,
                online_state,
                detail,
                ..BeyondPlayerInfo::default()
            })
        })
        .collect()
}

fn empty_detail() -> Detail {
    Detail::BydPlayerDetailOnlineInfo(BydPlayerDetailOnlineInfo::default())
}

/// Miliastra Wonderland social data, which no player has.
///
/// The client pairs the reply by `param`.
pub(crate) fn on_get_beyond_player_social_info(
    _: &mut World,
    _: &HandlerCtx,
    req: GetBeyondPlayerSocialInfoReq,
) -> GetBeyondPlayerSocialInfoRsp {
    GetBeyondPlayerSocialInfoRsp { param: req.param, ..Default::default() }
}

/// Reports go nowhere yet, the log keeps them.
pub(crate) fn on_player_report(
    _: &mut World,
    ctx: &HandlerCtx,
    req: PlayerReportReq,
) -> PlayerReportRsp {
    info!(
        "player {} reported {} for reason {:?}",
        ctx.uid, req.target_uid, req.reason
    );
    PlayerReportRsp {
        target_uid: req.target_uid,
        ..PlayerReportRsp::default()
    }
}

/// The brief fields the contact has.
fn contact_brief(profile: &ContactProfile) -> FriendBrief {
    let picture = ProfilePicture {
        avatar_id: profile.head_avatar_id.0,
        ..ProfilePicture::default()
    };
    FriendBrief {
        uid: SERVER_CONTACT_UID.0,
        nickname: profile.nickname.clone(),
        signature: profile.signature.clone(),
        name_card_id: profile.name_card_id,
        online_state: FriendOnlineState::ONLINE,
        is_game_source: true,
        profile_picture: Some(picture),
        ..FriendBrief::default()
    }
}

fn found_brief(world: &World, uid: Uid, entries: Result<Vec<BriefEntry>, Retcode>) -> FriendBrief {
    let entries = entries.unwrap_or_default();
    let found = entries.iter().find(|entry| entry.brief.uid == uid.0);

    found.map_or_else(
        || bare_brief(uid),
        |entry| friend_brief(world, &entry.brief, entry.online, &entry.remark),
    )
}

fn pushed_brief(world: &World, uid: Uid, brief: Option<PlayerBrief>) -> FriendBrief {
    brief.map_or_else(
        || bare_brief(uid),
        |brief| friend_brief(world, &brief, true, ""),
    )
}

fn retcode_of(result: Result<(), Retcode>) -> i32 {
    result.err().unwrap_or(Retcode::SUCC).0
}

fn send_to<M: open_shen_proto::Command>(world: &mut World, player: Entity, message: M) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::{Command, Packet};
    use open_shen_types::AvatarId;

    use super::*;
    use crate::call::{FriendRecord, SocialCall, SocialPush, on_social_push, on_social_reply};
    use crate::chat::contact::tests::{UID, world_with_player};
    use crate::friends::cache::SocialCache;
    use crate::testing::{calls, ctx, entry, only, only_of, packets, player_brief, ready};

    const FRIEND: Uid = Uid(100_000_002);
    const ASKER: Uid = Uid(100_000_003);

    fn block(other: Uid) -> AddBlacklistReq {
        AddBlacklistReq { target_uid: other.0, ..AddBlacklistReq::default() }
    }

    #[test]
    fn beyond_social_info_echoes_the_param_with_no_player() {
        let mut world = World::new();
        let player = world.spawn_empty().id();
        let req = GetBeyondPlayerSocialInfoReq {
            player_uid_list: vec![SERVER_CONTACT_UID.0],
            param: 0xFFFF_FFFE,
            ..GetBeyondPlayerSocialInfoReq::default()
        };

        let rsp = on_get_beyond_player_social_info(&mut world, &ctx(player), req);

        let expected = GetBeyondPlayerSocialInfoRsp {
            param: 0xFFFF_FFFE,
            ..GetBeyondPlayerSocialInfoRsp::default()
        };

        assert_eq!(rsp, expected);
    }

    #[test]
    fn online_states_keep_the_request_order_with_the_contact_online_and_unknown_uids_out() {
        let mut offline = entry(FRIEND.0, "Aether", true);
        offline.online = false;
        let entries = [entry(ASKER.0, "Paimon", false), offline];
        let uids = [FRIEND, Uid(100_000_404), SERVER_CONTACT_UID, ASKER];

        let states = online_states(&uids, &entries);

        let state = |uid: Uid, online_state, detail| BeyondPlayerInfo {
            uid: uid.0,
            online_state,
            detail,
            ..BeyondPlayerInfo::default()
        };

        let expected = [
            state(FRIEND, OnlineState::OFFLINE, None),
            state(
                SERVER_CONTACT_UID,
                OnlineState::ONLINE,
                Some(empty_detail()),
            ),
            state(ASKER, OnlineState::ONLINE, Some(empty_detail())),
        ];
        assert_eq!(states, expected);
    }

    fn beyond_poll(uids: &[Uid]) -> GetBeyondPlayerInfoReq {
        GetBeyondPlayerInfoReq {
            player_uid_list: uids.iter().map(|uid| uid.0).collect(),
            reason: 2,
            ..GetBeyondPlayerInfoReq::default()
        }
    }

    fn states_of(rsp: &GetBeyondPlayerInfoRsp) -> Vec<(u32, OnlineState)> {
        let infos = rsp.player_info_list.iter();
        infos.map(|info| (info.uid, info.online_state)).collect()
    }

    #[test]
    fn a_beyond_info_poll_asks_multi_and_answers_the_states_with_the_reason() {
        let (mut world, player) = world_with_player();
        let mut friend = entry(FRIEND.0, "Aether", true);
        friend.online = false;

        let req = beyond_poll(&[FRIEND, SERVER_CONTACT_UID]);
        on_get_beyond_player_info(&mut world, &ctx(player), req);
        let asked = answer(&mut world, player, Ok(SocialReply::Briefs(vec![friend])));

        let expected = SocialRequest::Briefs {
            uids: vec![FRIEND, SERVER_CONTACT_UID],
            purpose: BriefPurpose::Online { reason: 2 },
        };

        assert_eq!(asked, expected);
        let Packet::GetBeyondPlayerInfoRsp(rsp) = only(&mut world) else {
            panic!("a beyond info response expected");
        };

        assert_eq!((rsp.reason, rsp.retcode), (2, 0));
        let expected = [
            (FRIEND.0, OnlineState::OFFLINE),
            (SERVER_CONTACT_UID.0, OnlineState::ONLINE),
        ];
        assert_eq!(states_of(&rsp), expected);
    }

    #[test]
    fn a_beyond_info_poll_without_multi_answers_the_contact_alone() {
        let (mut world, player) = world_with_player();

        let req = beyond_poll(&[FRIEND, SERVER_CONTACT_UID]);
        on_get_beyond_player_info(&mut world, &ctx(player), req);
        answer(&mut world, player, Err(Retcode::SVR_ERROR));

        let Packet::GetBeyondPlayerInfoRsp(rsp) = only(&mut world) else {
            panic!("a beyond info response expected");
        };

        assert_eq!((rsp.reason, rsp.retcode), (2, 0));
        assert_eq!(
            states_of(&rsp),
            [(SERVER_CONTACT_UID.0, OnlineState::ONLINE)]
        );
    }

    fn kinds(packets: &[Packet]) -> Vec<open_shen_proto::MessageKind> {
        packets.iter().map(Packet::kind).collect()
    }

    /// Runs the one call pushed since the last settle against `reply`, as the game would.
    fn answer(
        world: &mut World,
        player: Entity,
        reply: Result<SocialReply, Retcode>,
    ) -> SocialRequest {
        let [call] = calls(world).try_into().unwrap();
        on_social_reply(world, player, call.ctx, call.request.clone(), reply);

        call.request
    }

    #[test]
    fn asking_yourself_answers_at_once() {
        let (mut world, player) = world_with_player();
        let req = AskAddFriendReq { target_uid: UID.0, ..AskAddFriendReq::default() };

        on_ask_add_friend(&mut world, &ctx(player), req);

        assert!(calls(&mut world).is_empty());
        let Packet::AskAddFriendRsp(rsp) = only(&mut world) else {
            panic!("an ask response expected");
        };

        assert_eq!(rsp.retcode, Retcode::CANNOT_ADD_SELF_FRIEND.0);
        assert_eq!(rsp.target_uid, UID.0);
    }

    #[test]
    fn the_contact_cannot_be_asked_deleted_or_blocked() {
        let (mut world, player) = world_with_player();
        let target_uid = SERVER_CONTACT_UID.0;

        let ask = AskAddFriendReq { target_uid, ..AskAddFriendReq::default() };
        on_ask_add_friend(&mut world, &ctx(player), ask);
        let delete = DeleteFriendReq { target_uid, ..DeleteFriendReq::default() };
        on_delete_friend(&mut world, &ctx(player), delete);
        let block = AddBlacklistReq { target_uid, ..AddBlacklistReq::default() };
        on_add_blacklist(&mut world, &ctx(player), block);

        assert!(calls(&mut world).is_empty());
        let refused = Retcode::CANNOT_ADD_TARGET_FRIEND.0;
        let retcodes: Vec<i32> = packets(&mut world)
            .iter()
            .map(|packet| match packet {
                Packet::AskAddFriendRsp(rsp) => rsp.retcode,
                Packet::DeleteFriendRsp(rsp) => rsp.retcode,
                Packet::AddBlacklistRsp(rsp) => rsp.retcode,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(retcodes, [refused, refused, refused]);
    }

    #[test]
    fn a_remark_over_twenty_characters_is_refused() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let remark = |remark_name: &str| SetFriendRemarkNameReq {
            uid: FRIEND.0,
            remark_name: remark_name.to_owned(),
            ..SetFriendRemarkNameReq::default()
        };

        on_set_remark(&mut world, &ctx(player), remark(&"é".repeat(21)));
        let refused = packets(&mut world);
        on_set_remark(&mut world, &ctx(player), remark(&"é".repeat(20)));

        let Packet::SetFriendRemarkNameRsp(rsp) = only_of(refused) else {
            panic!("a remark response expected");
        };

        assert_eq!(rsp.retcode, Retcode::REMARK_TOO_LONG.0);
        let stored = answer(&mut world, player, Ok(SocialReply::Done));
        let expected = SocialRequest::Remark { other: FRIEND, remark: "é".repeat(20) };
        assert_eq!(stored, expected);
        let Packet::SetFriendRemarkNameRsp(rsp) = only(&mut world) else {
            panic!("a remark response expected");
        };

        assert_eq!(
            (rsp.retcode, rsp.uid, rsp.is_clear_remark),
            (0, FRIEND.0, false)
        );
    }

    #[test]
    fn a_remark_is_trimmed_and_an_emoji_or_control_character_is_refused() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let remark = |remark_name: &str| SetFriendRemarkNameReq {
            uid: FRIEND.0,
            remark_name: remark_name.to_owned(),
            ..SetFriendRemarkNameReq::default()
        };

        on_set_remark(&mut world, &ctx(player), remark("pal \u{1f600}"));
        on_set_remark(&mut world, &ctx(player), remark("p\tal"));
        let refused = packets(&mut world);
        on_set_remark(
            &mut world,
            &ctx(player),
            remark(&format!("  {}  ", "é".repeat(20))),
        );

        let retcodes: Vec<i32> = refused
            .iter()
            .map(|packet| match packet {
                Packet::SetFriendRemarkNameRsp(rsp) => rsp.retcode,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(retcodes, [Retcode::REMARK_UTF8_ERROR.0; 2]);
        let stored = answer(&mut world, player, Ok(SocialReply::Done));
        let expected = SocialRequest::Remark { other: FRIEND, remark: "é".repeat(20) };
        assert_eq!(stored, expected);
    }

    #[test]
    fn a_remark_keeps_the_unicode_spaces_around_it() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let req = SetFriendRemarkNameReq {
            uid: FRIEND.0,
            remark_name: " \u{3000}pal\u{a0}\n".to_owned(),
            ..SetFriendRemarkNameReq::default()
        };

        on_set_remark(&mut world, &ctx(player), req);

        let stored = answer(&mut world, player, Ok(SocialReply::Done));
        let expected = SocialRequest::Remark {
            other: FRIEND,
            remark: "\u{3000}pal\u{a0}".to_owned(),
        };

        assert_eq!(stored, expected);
    }

    #[test]
    fn a_blank_remark_clears_it() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let blank = SetFriendRemarkNameReq {
            uid: FRIEND.0,
            remark_name: "   ".to_owned(),
            ..SetFriendRemarkNameReq::default()
        };

        on_set_remark(&mut world, &ctx(player), blank);

        let stored = answer(&mut world, player, Ok(SocialReply::Done));
        let cleared = SocialRequest::Remark { other: FRIEND, remark: String::new() };
        assert_eq!(stored, cleared);
        let Packet::SetFriendRemarkNameRsp(rsp) = only(&mut world) else {
            panic!("a remark response expected");
        };

        assert!(rsp.is_clear_remark);
    }

    #[test]
    fn a_remark_is_checked_for_self_then_length_then_friendship() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let remark = |uid: Uid, remark_name: String| SetFriendRemarkNameReq {
            uid: uid.0,
            remark_name,
            ..SetFriendRemarkNameReq::default()
        };

        let stranger = Uid(100_000_009);

        on_set_remark(&mut world, &ctx(player), remark(UID, "é".repeat(21)));
        on_set_remark(&mut world, &ctx(player), remark(stranger, "é".repeat(21)));
        on_set_remark(&mut world, &ctx(player), remark(stranger, "pal".to_owned()));

        assert!(calls(&mut world).is_empty());
        let retcodes: Vec<i32> = packets(&mut world)
            .iter()
            .map(|packet| match packet {
                Packet::SetFriendRemarkNameRsp(rsp) => rsp.retcode,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        let expected = [Retcode::FAIL, Retcode::REMARK_TOO_LONG, Retcode::NOT_FRIEND];
        assert_eq!(retcodes, expected.map(|retcode| retcode.0));
    }

    #[test]
    fn asking_a_friend_answers_already_friends_without_calling_multi() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let ask =
            |target: Uid| AskAddFriendReq { target_uid: target.0, ..AskAddFriendReq::default() };

        on_ask_add_friend(&mut world, &ctx(player), ask(FRIEND));
        let refused = packets(&mut world);
        on_ask_add_friend(&mut world, &ctx(player), ask(ASKER));

        let Packet::AskAddFriendRsp(rsp) = only_of(refused) else {
            panic!("an ask response expected");
        };

        assert_eq!(rsp.retcode, Retcode::PLAYER_ALREADY_IS_FRIEND.0);
        let asked = answer(&mut world, player, Err(Retcode::IN_TARGET_BLACKLIST));
        assert_eq!(asked, SocialRequest::Ask { to: ASKER });
        let Packet::AskAddFriendRsp(rsp) = only(&mut world) else {
            panic!("an ask response expected");
        };

        assert_eq!(
            (rsp.retcode, rsp.target_uid),
            (Retcode::IN_TARGET_BLACKLIST.0, ASKER.0)
        );
    }

    #[test]
    fn without_the_contact_profile_the_friend_list_and_is_friend_leave_it_out() {
        let (mut world, player) = world_with_player();
        world.remove_resource::<ContactProfile>();

        on_get_friend_list(&mut world, &ctx(player), GetPlayerFriendListReq::default());
        let record = FriendRecord { friends: vec![FRIEND], ..FriendRecord::default() };
        answer(&mut world, player, Ok(SocialReply::Record(record)));
        let briefs = vec![entry(FRIEND.0, "Aether", true)];
        answer(&mut world, player, Ok(SocialReply::Briefs(briefs)));

        let Packet::GetPlayerFriendListRsp(rsp) = only(&mut world) else {
            panic!("a friend list expected");
        };

        let friends: Vec<u32> = rsp.friend_list.iter().map(|brief| brief.uid).collect();
        assert_eq!(friends, [FRIEND.0]);
        assert!(!cache::is_friend(&world, player, SERVER_CONTACT_UID));
    }

    #[test]
    fn the_friend_list_holds_the_contact_then_friends_and_askers() {
        let (mut world, player) = world_with_player();
        world.insert_resource(ContactProfile {
            nickname: "Server".to_owned(),
            signature: "Type help".to_owned(),
            head_avatar_id: AvatarId(10_000_005),
            name_card_id: 210_001,
        });

        on_get_friend_list(&mut world, &ctx(player), GetPlayerFriendListReq::default());
        let record = FriendRecord {
            friends: vec![FRIEND],
            asks: vec![ASKER],
            blacklist: Vec::new(),
        };

        let fetched = answer(&mut world, player, Ok(SocialReply::Record(record)));
        let mut friend = entry(FRIEND.0, "Aether", true);
        friend.online = false;
        friend.remark = "bro".to_owned();
        let briefs = vec![friend, entry(ASKER.0, "Paimon", false)];
        let asked = answer(&mut world, player, Ok(SocialReply::Briefs(briefs)));

        assert_eq!(fetched, SocialRequest::FetchRecord { generation: 0 });
        let expected = SocialRequest::Briefs {
            uids: vec![FRIEND, ASKER],
            purpose: BriefPurpose::FriendList,
        };

        assert_eq!(asked, expected);
        let Packet::GetPlayerFriendListRsp(rsp) = only(&mut world) else {
            panic!("a friend list expected");
        };

        let friends: Vec<u32> = rsp.friend_list.iter().map(|brief| brief.uid).collect();
        assert_eq!(friends, [SERVER_CONTACT_UID.0, FRIEND.0]);
        let contact = &rsp.friend_list[0];
        assert_eq!(
            (contact.nickname.as_str(), contact.name_card_id),
            ("Server", 210_001)
        );
        assert_eq!(contact.online_state, FriendOnlineState::ONLINE);
        let friend = &rsp.friend_list[1];
        assert_eq!(friend.online_state, FriendOnlineState::DISCONNECT);
        assert_eq!(friend.remark_name, "bro");
        assert_eq!(rsp.ask_friend_list[0].nickname, "Paimon");
    }

    #[test]
    fn a_friend_list_without_multi_holds_the_contact_alone() {
        let (mut world, player) = world_with_player();

        on_get_friend_list(&mut world, &ctx(player), GetPlayerFriendListReq::default());
        answer(&mut world, player, Err(Retcode::SVR_ERROR));

        assert!(calls(&mut world).is_empty());
        let Packet::GetPlayerFriendListRsp(rsp) = only(&mut world) else {
            panic!("a friend list expected");
        };

        assert_eq!(rsp.retcode, 0);
        let friends: Vec<u32> = rsp.friend_list.iter().map(|brief| brief.uid).collect();
        assert_eq!(friends, [SERVER_CONTACT_UID.0]);
        let cache = world.get::<SocialCache>(player).unwrap();
        assert_eq!(cache.state(), CacheState::Failed);
    }

    #[test]
    fn an_accept_reply_adds_the_friend_and_answers_alone() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[], &[ASKER.0]);
        let req = DealAddFriendReq {
            target_uid: ASKER.0,
            deal_add_friend_result: DealAddFriendResultType::ACCEPT,
            ..DealAddFriendReq::default()
        };

        on_deal_add_friend(&mut world, &ctx(player), req);
        let dealt = answer(&mut world, player, Ok(SocialReply::Done));

        let deal = SocialRequest::Deal { from: ASKER, deal: Deal::Accept };
        assert_eq!(dealt, deal);
        assert!(calls(&mut world).is_empty());
        let Packet::DealAddFriendRsp(rsp) = only(&mut world) else {
            panic!("a deal response alone expected");
        };

        assert_eq!(
            (rsp.retcode, rsp.target_uid, rsp.deal_add_friend_result),
            (0, ASKER.0, DealAddFriendResultType::ACCEPT)
        );
        let cache = world.get::<SocialCache>(player).unwrap();
        assert!(cache.friends.contains(&ASKER) && cache.asks.is_empty());
    }

    #[test]
    fn a_failed_refetch_over_a_ready_cache_still_lists_the_cached_friends() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[ASKER.0]);

        on_get_friend_list(&mut world, &ctx(player), GetPlayerFriendListReq::default());
        answer(&mut world, player, Err(Retcode::SVR_ERROR));
        let [call] = calls(&mut world).try_into().unwrap();

        let expected = SocialRequest::Briefs {
            uids: vec![FRIEND, ASKER],
            purpose: BriefPurpose::FriendList,
        };

        assert_eq!(call.request, expected);
        assert!(packets(&mut world).is_empty());
        let cache = world.get::<SocialCache>(player).unwrap();
        assert_eq!(cache.state(), CacheState::Ready);
    }

    #[test]
    fn a_record_fetched_before_a_block_is_fetched_again() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);

        on_get_friend_list(&mut world, &ctx(player), GetPlayerFriendListReq::default());
        let [fetch] = calls(&mut world).try_into().unwrap();
        on_add_blacklist(&mut world, &ctx(player), block(FRIEND));
        answer(&mut world, player, Ok(SocialReply::Done));
        answer(&mut world, player, Ok(SocialReply::Briefs(Vec::new())));
        packets(&mut world);
        let stale = FriendRecord { friends: vec![FRIEND], ..FriendRecord::default() };
        let reply = Ok(SocialReply::Record(stale));
        on_social_reply(&mut world, player, fetch.ctx, fetch.request.clone(), reply);
        let [again] = calls(&mut world).try_into().unwrap();

        assert_eq!(fetch.request, SocialRequest::FetchRecord { generation: 0 });
        assert_eq!(again.request, SocialRequest::FetchRecord { generation: 1 });
        let seq = |call: &SocialCall| call.ctx.map(|ctx| ctx.client_seq);
        assert_eq!(seq(&again), seq(&fetch));
        assert_eq!(cache::blacklist(&world, player), [FRIEND]);
        assert!(!cache::is_friend(&world, player, FRIEND));
        assert!(packets(&mut world).is_empty());
    }

    #[test]
    fn the_blacklist_waits_for_a_filled_cache_and_a_failed_one_is_fetched_again() {
        let (mut world, player) = world_with_player();
        cache::on_spawned(&mut world, player);
        answer(&mut world, player, Err(Retcode::SVR_ERROR));

        on_get_blacklist(&mut world, &ctx(player), GetPlayerBlacklistReq::default());

        let Packet::GetPlayerBlacklistRsp(rsp) = only(&mut world) else {
            panic!("a blacklist response expected");
        };

        assert_eq!(rsp.retcode, Retcode::SVR_ERROR.0);
        let [call] = calls(&mut world).try_into().unwrap();
        assert_eq!(call.request, SocialRequest::FetchRecord { generation: 0 });
        assert!(call.ctx.is_none());
    }

    #[test]
    fn the_ask_list_holds_the_cached_askers_briefs_without_one_dealt_meanwhile() {
        let (mut world, player) = world_with_player();
        let other = Uid(100_000_004);
        ready(&mut world, player, &[FRIEND.0], &[ASKER.0, other.0]);

        let req = GetPlayerAskFriendListReq::default();
        on_get_ask_friend_list(&mut world, &ctx(player), req);
        cache::edit(&mut world, player).asks.remove(&other);
        let briefs = vec![
            entry(ASKER.0, "Paimon", false),
            entry(other.0, "Dainsleif", false),
        ];
        let asked = answer(&mut world, player, Ok(SocialReply::Briefs(briefs)));

        let expected = SocialRequest::Briefs {
            uids: vec![ASKER, other],
            purpose: BriefPurpose::AskList,
        };

        assert_eq!(asked, expected);
        let Packet::GetPlayerAskFriendListRsp(rsp) = only(&mut world) else {
            panic!("an ask list expected");
        };

        assert_eq!(rsp.retcode, 0);
        let askers: Vec<&str> = rsp
            .ask_friend_list
            .iter()
            .map(|brief| brief.nickname.as_str())
            .collect();
        assert_eq!(askers, ["Paimon"]);
        assert_eq!(rsp.ask_friend_list[0].uid, ASKER.0);
    }

    #[test]
    fn an_empty_ask_list_answers_without_calling_multi() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);

        on_get_ask_friend_list(
            &mut world,
            &ctx(player),
            GetPlayerAskFriendListReq::default(),
        );

        assert!(calls(&mut world).is_empty());
        let Packet::GetPlayerAskFriendListRsp(rsp) = only(&mut world) else {
            panic!("an ask list expected");
        };

        assert_eq!((rsp.retcode, rsp.ask_friend_list.len()), (0, 0));
    }

    #[test]
    fn the_ask_list_forwards_multis_retcode() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[], &[ASKER.0]);

        on_get_ask_friend_list(
            &mut world,
            &ctx(player),
            GetPlayerAskFriendListReq::default(),
        );
        answer(&mut world, player, Err(Retcode::SVR_ERROR));

        let Packet::GetPlayerAskFriendListRsp(rsp) = only(&mut world) else {
            panic!("an ask list expected");
        };

        assert_eq!(rsp.retcode, Retcode::SVR_ERROR.0);
        assert!(rsp.ask_friend_list.is_empty());
    }

    #[test]
    fn the_ask_list_waits_for_a_filled_cache_and_a_failed_one_is_fetched_again() {
        let (mut world, player) = world_with_player();
        cache::on_spawned(&mut world, player);
        answer(&mut world, player, Err(Retcode::SVR_ERROR));

        on_get_ask_friend_list(
            &mut world,
            &ctx(player),
            GetPlayerAskFriendListReq::default(),
        );

        let Packet::GetPlayerAskFriendListRsp(rsp) = only(&mut world) else {
            panic!("an ask list expected");
        };

        assert_eq!(rsp.retcode, Retcode::SVR_ERROR.0);
        let [call] = calls(&mut world).try_into().unwrap();
        assert_eq!(call.request, SocialRequest::FetchRecord { generation: 0 });
        assert!(call.ctx.is_none());
    }

    #[test]
    fn a_block_reply_removes_the_friend_from_the_cache() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);

        on_add_blacklist(&mut world, &ctx(player), block(FRIEND));
        let blocked = answer(&mut world, player, Ok(SocialReply::Done));
        let briefs = vec![entry(FRIEND.0, "Aether", false)];
        answer(&mut world, player, Ok(SocialReply::Briefs(briefs)));

        assert_eq!(blocked, SocialRequest::Block { other: FRIEND });
        let cache = world.get::<SocialCache>(player).unwrap();
        assert!(!cache.friends.contains(&FRIEND));
        assert!(cache.blacklist.contains(&FRIEND));
        assert_eq!(cache::blacklist(&world, player), [FRIEND]);
        let Packet::AddBlacklistRsp(rsp) = only(&mut world) else {
            panic!("a blacklist response expected");
        };

        assert_eq!(rsp.target_friend_brief.unwrap().nickname, "Aether");
    }

    #[test]
    fn pushes_keep_the_cache_current_and_reach_the_client() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);

        let brief = Some(player_brief(ASKER.0, "Paimon"));
        on_social_push(&mut world, player, SocialPush::Asked { from: ASKER, brief });
        let asked = world
            .get::<SocialCache>(player)
            .unwrap()
            .asks
            .contains(&ASKER);
        on_social_push(
            &mut world,
            player,
            SocialPush::Added { uid: ASKER, brief: None },
        );
        on_social_push(&mut world, player, SocialPush::Removed { uid: FRIEND });

        assert!(asked);
        let sent = packets(&mut world);
        let expected = [
            AskAddFriendNotify::KIND,
            AddFriendNotify::KIND,
            DeleteFriendNotify::KIND,
        ];
        assert_eq!(kinds(&sent), expected);
        let Packet::AskAddFriendNotify(notify) = &sent[0] else {
            unreachable!();
        };

        let brief = notify.target_friend_brief.as_ref().unwrap();
        assert_eq!(brief.online_state, FriendOnlineState::ONLINE);
        let cache = world.get::<SocialCache>(player).unwrap();
        let friends: Vec<Uid> = cache.friends.iter().copied().collect();
        assert_eq!((friends, cache.asks.is_empty()), (vec![ASKER], true));
    }
}
