//! Wish records and the authkey the history page checks; the game runs both intents.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GetAuthkeyReq, GetAuthkeyRsp};
use open_shen_types::{ItemId, Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::types::GachaType;

/// The global client's `game_biz`.
const GAME_BIZ: &str = "hk4e_global";

/// One `R.dbgate.gacha.append`, fire and forget: the pulls are already in the save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppendGachaRecords {
    pub uid: Uid,
    /// The banner's own type, as official logs it: a wish-2 pull is 400, not its pity key's 301.
    pub gacha_type: GachaType,
    pub schedule_id: u32,
    pub at: UnixMillis,
    /// Pull order.
    pub items: Vec<ItemId>,
}

/// Answered through `on_authkey_issued` once sdk replies.
#[derive(Clone, Debug)]
pub struct IssueAuthkey {
    pub uid: Uid,
    pub ctx: HandlerCtx,
    pub req: GetAuthkeyReq,
}

impl Intent for AppendGachaRecords {}
impl Intent for IssueAuthkey {}

pub(crate) fn on_get_authkey(world: &mut World, ctx: &HandlerCtx, req: GetAuthkeyReq) {
    let issue = IssueAuthkey {
        uid: ctx.uid,
        ctx: *ctx,
        req,
    };
    request(world, issue);
}

/// The executor's way back in; any sdk failure answers `SVR_ERROR` with an empty authkey.
pub fn on_authkey_issued(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &GetAuthkeyReq,
    result: Result<String, Retcode>,
) {
    let (authkey, retcode) = match result {
        Ok(authkey) => (authkey, Retcode::SUCC),
        Err(retcode) => {
            debug!("authkey for {} not issued: retcode {}", ctx.uid, retcode.0);
            (String::new(), Retcode::SVR_ERROR)
        }
    };

    let rsp = GetAuthkeyRsp {
        authkey,
        game_biz: GAME_BIZ.to_owned(),
        auth_appid: req.auth_appid.clone(),
        retcode: retcode.0,
        sign_type: req.sign_type,
        authkey_ver: req.authkey_ver,
        ..GetAuthkeyRsp::default()
    };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn req() -> GetAuthkeyReq {
        GetAuthkeyReq {
            auth_appid: "webview_gacha".to_owned(),
            authkey_ver: 1,
            sign_type: 2,
            ..GetAuthkeyReq::default()
        }
    }

    #[test]
    fn get_authkey_pushes_one_issue_intent() {
        let mut harness = Harness::new(CHARACTER);
        let ctx = harness.ctx();

        on_get_authkey(&mut harness.world, &ctx, req());
        harness.settle();

        let pushed = harness.authkeys();
        assert_eq!(pushed.len(), 1);
        assert_eq!(pushed[0].uid, UID);
        assert_eq!(pushed[0].req, req());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn an_issued_authkey_is_answered_with_the_request_fields_echoed() {
        let mut harness = Harness::new(CHARACTER);
        let ctx = harness.ctx();

        on_authkey_issued(
            &mut harness.world,
            &ctx,
            &req(),
            Ok("1.10001.key".to_owned()),
        );

        let rsp = harness.sent_of::<GetAuthkeyRsp>().remove(0);
        assert_eq!(rsp.authkey, "1.10001.key");
        assert_eq!(rsp.game_biz, "hk4e_global");
        assert_eq!(rsp.auth_appid, "webview_gacha");
        assert_eq!((rsp.authkey_ver, rsp.sign_type, rsp.retcode), (1, 2, 0));
    }

    #[test]
    fn an_sdk_failure_answers_svr_error() {
        let mut harness = Harness::new(CHARACTER);
        let ctx = harness.ctx();

        on_authkey_issued(&mut harness.world, &ctx, &req(), Err(Retcode::FAIL));

        let rsp = harness.sent_of::<GetAuthkeyRsp>().remove(0);
        assert_eq!(rsp.retcode, Retcode::SVR_ERROR.0);
        assert!(rsp.authkey.is_empty());
    }
}
