//! Friends lending an avatar to an activity: the briefs multi holds, asked for by the game.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ChannellerSlabAssistInfo, ExpeditionStartReq};
use open_shen_types::{Retcode, Uid};

/// A friend's brief as an assist reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FriendBrief {
    pub uid: Uid,
    pub nickname: String,
    pub avatars: Vec<ShownAvatar>,
}

/// One avatar of a friend's showcase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShownAvatar {
    pub avatar_id: u32,
    pub level: u32,
    pub costume_id: u32,
}

impl FriendBrief {
    /// Assists read the showcase, where a level of 0 counts as not shown.
    pub fn shown(&self, avatar_id: u32) -> Option<ShownAvatar> {
        let mut shown = self.avatars.iter().copied();

        shown.find(|avatar| avatar.avatar_id == avatar_id && avatar.level != 0)
    }
}

/// The request waiting on the briefs.
#[derive(Clone, Debug, PartialEq)]
pub enum AssistAsk {
    SlabSave(Vec<ChannellerSlabAssistInfo>),
    ExpeditionStart(ExpeditionStartReq),
}

/// Asks the game for `uids`' briefs.
///
/// It answers through `on_friend_briefs` with friends only.
#[derive(Clone, Debug)]
pub struct FetchFriendBriefs {
    pub ctx: HandlerCtx,
    pub uids: Vec<Uid>,
    pub ask: AssistAsk,
}

impl Intent for FetchFriendBriefs {}

/// The game's answer to `fetch`.
///
/// A failed fetch fails the waiting request with its retcode.
pub fn on_friend_briefs(
    world: &mut World,
    fetch: FetchFriendBriefs,
    briefs: Result<Vec<FriendBrief>, Retcode>,
) {
    let FetchFriendBriefs { ctx, ask, .. } = fetch;
    match ask {
        AssistAsk::SlabSave(infos) => {
            crate::activities::channeller_slab::buff::save_assist_briefed(
                world, &ctx, infos, briefs,
            );
        }
        AssistAsk::ExpeditionStart(req) => {
            // The friend list's brief is read, so a failed fetch is a friend not found.
            let brief = briefs.ok().and_then(|briefs| briefs.into_iter().next());
            crate::activities::expedition::path::start_briefed(world, &ctx, req, brief);
        }
    }
}
