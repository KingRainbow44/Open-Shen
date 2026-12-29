//! What Stygian Onslaught's pages ask for before they open.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    LeyLineChallengeAvailableReliquaryNotify, LeyLineChallengeGetAvailableReliquaryReq,
    LeyLineChallengeGetFriendDataReq, LeyLineChallengeGetFriendDataRsp,
    LeyLineChallengeGetPopularAvatarReq, LeyLineChallengeGetPopularAvatarRsp,
    LeyLineChallengeGetResidentInfoReq, LeyLineChallengeGetResidentInfoRsp,
};
use open_shen_resources::NewActivityType;
use open_shen_types::Retcode;

use super::{available_reliquaries, resident_info, run};
use crate::dungeon_context::opening_of_type;

/// The friend, review and lock pages wait for it.
pub(crate) fn on_resident_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: LeyLineChallengeGetResidentInfoReq,
) -> LeyLineChallengeGetResidentInfoRsp {
    let opening = opening_of_type(world, ctx.player, NewActivityType::LeyLineChallenge);
    let Some((activity, _)) = opening else {
        return LeyLineChallengeGetResidentInfoRsp {
            retcode: Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN.0,
            ..LeyLineChallengeGetResidentInfoRsp::default()
        };
    };

    LeyLineChallengeGetResidentInfoRsp {
        resident_info: Some(resident_info(world, ctx.player, activity)),
        ..LeyLineChallengeGetResidentInfoRsp::default()
    }
}

pub(crate) fn on_popular_avatars(
    world: &mut World,
    _: &HandlerCtx,
    _: LeyLineChallengeGetPopularAvatarReq,
) -> LeyLineChallengeGetPopularAvatarRsp {
    LeyLineChallengeGetPopularAvatarRsp {
        popular_avatar_list: run::popular_avatars(world),
        ..LeyLineChallengeGetPopularAvatarRsp::default()
    }
}

/// The 7.3 relic dialog waits for the open domains, which the client knows only as a notify.
pub(crate) fn on_available_reliquaries(
    world: &mut World,
    ctx: &HandlerCtx,
    _: LeyLineChallengeGetAvailableReliquaryReq,
) -> LeyLineChallengeAvailableReliquaryNotify {
    if opening_of_type(world, ctx.player, NewActivityType::LeyLineChallenge).is_none() {
        return LeyLineChallengeAvailableReliquaryNotify {
            retcode: Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN.0,
            ..LeyLineChallengeAvailableReliquaryNotify::default()
        };
    }

    available_reliquaries(world)
}

/// The reply holds no data, the client only wants to hear that its friends' records are in.
pub(crate) fn on_friend_data(
    _: &mut World,
    _: &HandlerCtx,
    _: LeyLineChallengeGetFriendDataReq,
) -> LeyLineChallengeGetFriendDataRsp {
    LeyLineChallengeGetFriendDataRsp::default()
}
