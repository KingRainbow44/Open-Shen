//! What this crate asks multi's social service, and its replies and pushes as the game hands them.

use open_shen_common::proto::{ChatMessageBin, PlayerBrief};
use open_shen_ecs::prelude::*;
use open_shen_proto::game::ShowAvatarInfo;
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::friends::cache;
use crate::profile::showcase;
use crate::{chat, friends, profile};

/// The game executes it through multi and answers with `on_social_reply`.
#[derive(Clone, Debug)]
pub struct SocialCall {
    pub uid: Uid,
    pub ctx: Option<HandlerCtx>,
    pub request: SocialRequest,
}

impl Intent for SocialCall {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocialRequest {
    /// Stale once the cache's `generation` moves past it.
    FetchRecord {
        generation: u64,
    },
    Ask {
        to: Uid,
    },
    Deal {
        from: Uid,
        deal: Deal,
    },
    Delete {
        other: Uid,
    },
    Block {
        other: Uid,
    },
    Unblock {
        other: Uid,
    },
    Remark {
        other: Uid,
        remark: String,
    },
    Briefs {
        uids: Vec<Uid>,
        purpose: BriefPurpose,
    },
    SendChat {
        to: Uid,
        body: ChatBody,
    },
    PullChat {
        peer: Uid,
        count: u32,
    },
    PullRecent,
    /// The chat read mark of `peer`, which is only logged.
    ReadChat {
        peer: Uid,
    },
    /// Served by the shown player's partition.
    ShowAvatars {
        of: Uid,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deal {
    Accept,
    Reject,
}

/// What the briefs are for, so the reply knows which answer to build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BriefPurpose {
    FriendList,
    AskList,
    Blacklist,
    /// `GetPlayerSocialDetailReq`, whose reply echoes `param`.
    Detail {
        param: u32,
    },
    Blocked,
    /// The 7.2 `GetBeyondPlayerInfoReq` poll, whose reply echoes `reason`.
    Online {
        reason: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatBody {
    Text(String),
    Icon(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum SocialReply {
    Done,
    Record(FriendRecord),
    /// Multi leaves unknown uids out.
    Briefs(Vec<BriefEntry>),
    ChatSent {
        seq: u32,
        at: UnixMillis,
    },
    /// Oldest first.
    Chat(Vec<ChatMessageBin>),
    Recent(Vec<RecentChat>),
    ShowAvatars(Vec<ShowAvatarInfo>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FriendRecord {
    pub friends: Vec<Uid>,
    pub asks: Vec<Uid>,
    pub blacklist: Vec<Uid>,
}

/// One stored brief and the viewer's relation to its player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BriefEntry {
    pub brief: PlayerBrief,
    pub online: bool,
    pub friend: bool,
    pub blocked: bool,
    pub remark: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecentChat {
    pub peer: Uid,
    pub last: ChatMessageBin,
    pub unread: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SocialPush {
    Asked {
        from: Uid,
        brief: Option<PlayerBrief>,
    },
    Added {
        uid: Uid,
        brief: Option<PlayerBrief>,
    },
    Removed {
        uid: Uid,
    },
    Chat(ChatMessageBin),
}

/// `request` is the one the call carried, so the reply knows what it answers.
pub fn on_social_reply(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    request: SocialRequest,
    reply: Result<SocialReply, Retcode>,
) {
    match request {
        SocialRequest::FetchRecord { generation } => {
            friends::on_record(world, player, ctx, generation, reply);
        }
        SocialRequest::Ask { to } => friends::on_asked(world, ctx, to, reply),
        SocialRequest::Deal { from, deal } => {
            friends::on_dealt(world, player, ctx, from, deal, reply)
        }
        SocialRequest::Delete { other } => friends::on_deleted(world, player, ctx, other, reply),
        SocialRequest::Block { other } => friends::on_blocked(world, player, ctx, other, reply),
        SocialRequest::Unblock { other } => friends::on_unblocked(world, player, ctx, other, reply),
        SocialRequest::Remark { other, remark } => {
            friends::on_remarked(world, ctx, other, remark, reply);
        }
        SocialRequest::Briefs { uids, purpose } => {
            let entries = expect(reply, |reply| match reply {
                SocialReply::Briefs(entries) => Some(entries),
                _ => None,
            });
            on_briefs(world, player, ctx, &uids, purpose, entries);
        }
        SocialRequest::SendChat { to, body } => chat::on_sent(world, player, ctx, to, body, reply),
        SocialRequest::PullChat { peer, .. } => chat::on_pulled(world, player, ctx, peer, reply),
        SocialRequest::PullRecent => chat::on_recent(world, player, ctx, reply),
        SocialRequest::ReadChat { peer } => debug!("read mark for {peer} sent: {:?}", reply.err()),
        SocialRequest::ShowAvatars { of } => showcase::on_show_avatars(world, ctx, of, reply),
    }
}

pub fn on_social_push(world: &mut World, player: Entity, push: SocialPush) {
    match push {
        SocialPush::Asked { from, brief } => friends::on_asked_push(world, player, from, brief),
        SocialPush::Added { uid, brief } => friends::on_added_push(world, player, uid, brief),
        SocialPush::Removed { uid } => friends::on_removed_push(world, player, uid),
        SocialPush::Chat(message) => chat::on_chat_push(world, player, &message),
    }
}

fn on_briefs(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    uids: &[Uid],
    purpose: BriefPurpose,
    entries: Result<Vec<BriefEntry>, Retcode>,
) {
    match purpose {
        BriefPurpose::FriendList => friends::on_friend_briefs(world, player, ctx, entries),
        BriefPurpose::AskList => friends::on_ask_briefs(world, player, ctx, entries),
        BriefPurpose::Blacklist => friends::on_blacklist_briefs(world, ctx, entries),
        BriefPurpose::Detail { param } => profile::on_detail_brief(world, ctx, param, entries),
        BriefPurpose::Blocked => friends::on_blocked_brief(world, ctx, uids, entries),
        BriefPurpose::Online { reason } => {
            friends::on_online_briefs(world, ctx, uids, reason, entries)
        }
    }
}

/// The reply as `T`.
///
/// Another shape is the glue's bug and answers as `SVR_ERROR`.
pub(crate) fn expect<T>(
    reply: Result<SocialReply, Retcode>,
    pick: impl FnOnce(SocialReply) -> Option<T>,
) -> Result<T, Retcode> {
    pick(reply?).ok_or_else(|| {
        debug!("social reply of the wrong shape dropped");
        Retcode::SVR_ERROR
    })
}

pub(crate) fn done(reply: Result<SocialReply, Retcode>) -> Result<(), Retcode> {
    expect(reply, |reply| (reply == SocialReply::Done).then_some(()))
}

/// Pushes `request` for the player whose request `ctx` waits on, after any record retry.
pub(crate) fn call(world: &mut World, ctx: &HandlerCtx, request: SocialRequest) {
    cache::retry(world, ctx.player);
    let call = SocialCall { uid: ctx.uid, ctx: Some(*ctx), request };
    open_shen_ecs::prelude::request(world, call);
}
