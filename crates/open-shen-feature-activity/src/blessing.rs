//! Official `BlessingActivity`'s accept of a friend's picture; no picture is ever received here.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{BlessingAcceptGivePicReq, BlessingAcceptGivePicRsp};
use open_shen_resources::NewActivityType;
use open_shen_types::Retcode;
use tracing::debug;

use crate::dungeon_context::opening_of_type;

/// Official `onBlessingAcceptGivePicReq`; `BlessingGiveFriendPicReq` fills the received pictures.
pub(crate) fn on_accept_give_pic(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BlessingAcceptGivePicReq,
) -> BlessingAcceptGivePicRsp {
    let opening = opening_of_type(world, ctx.player, NewActivityType::Blessing);
    // Official refuses its own uid first; any other finds no received picture, so both fail.
    let retcode = match opening {
        Some(_) => Retcode::FAIL,
        None => Retcode::ACTIVITY_CLOSE,
    };
    debug!(
        "{} cannot accept picture {} of {}: {retcode:?}",
        ctx.uid, req.index, req.uid
    );

    BlessingAcceptGivePicRsp {
        uid: req.uid,
        retcode: retcode.0,
        index: req.index,
        ..BlessingAcceptGivePicRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn accept(harness: &mut Harness, uid: u32) -> BlessingAcceptGivePicRsp {
        let req = BlessingAcceptGivePicReq {
            uid,
            index: 2,
            ..BlessingAcceptGivePicReq::default()
        };
        harness.request(req.into())
    }

    #[test]
    fn an_accept_finds_no_received_picture_and_echoes_the_sender_and_index() {
        let mut harness = Harness::open(BLESSING);

        let own = accept(&mut harness, UID.0);
        let friend = accept(&mut harness, UID.0 + 1);

        let fail = Retcode::FAIL.0;
        let answer = |rsp: &BlessingAcceptGivePicRsp| (rsp.retcode, rsp.uid, rsp.index, rsp.pic_id);
        assert_eq!(answer(&own), (fail, UID.0, 2, 0));
        assert_eq!(answer(&friend), (fail, UID.0 + 1, 2, 0));
    }

    #[test]
    fn an_accept_without_a_blessing_answers_activity_close_still_echoing() {
        let mut harness = Harness::new();

        let rsp = accept(&mut harness, UID.0 + 1);

        let close = Retcode::ACTIVITY_CLOSE.0;
        assert_eq!((rsp.retcode, rsp.uid, rsp.index), (close, UID.0 + 1, 2));
    }
}
