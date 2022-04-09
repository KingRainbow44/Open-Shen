//! The gacha glue: the `AppendGachaRecords` and `IssueAuthkey` executors, the calendar fetch.

use open_shen_ecs::prelude::{PlayerPhase, Registrar, World};
use open_shen_feature_gacha::{AppendGachaRecords, IssueAuthkey, on_authkey_issued};
use open_shen_transport::catalogue::{dbgate, sdk};
use open_shen_transport::proto::{AppendGachaRecordsReq, IssueAuthkeyReq};
use open_shen_transport::{Broker, Context};
use open_shen_types::{Retcode, Uid};
use tracing::{debug, warn};

use crate::multi::{calendar, calls};
use crate::runtime::defer;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(append_records);
    r.on_intent(issue_authkey);
    r.init_world(|world, _| calendar::refresh(world));
    // A sleeping world reused for a returning player missed every push since it slept.
    r.on_player(PlayerPhase::Spawned, |world, _| calendar::refresh(world));
}

/// Fire and forget: the pulls are already in the save, the records only feed the history page.
fn append_records(world: &mut World, intent: AppendGachaRecords) {
    let uid = intent.uid;
    let request = AppendGachaRecordsReq {
        uid: uid.0,
        gacha_type: intent.gacha_type.code(),
        schedule_id: intent.schedule_id,
        at_ms: intent.at.0,
        item_ids: intent.items.iter().map(|item| item.0).collect(),
        ..AppendGachaRecordsReq::default()
    };
    defer(world, move |cx| {
        let broker = cx.env().broker.clone();
        cx.env().login.spawn(async move {
            let route = broker.route(&dbgate::GACHA_APPEND);
            let context = Context::for_player(uid);
            match broker.request(&route, &request, &context).await {
                Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => {}
                Ok(rsp) => warn!("wish records of {uid} refused: retcode {}", rsp.retcode),
                Err(error) => warn!("wish records of {uid} not stored: {error}"),
            }
        });
    });
}

/// Answered on the world once sdk replies; a player gone by then gets nothing.
fn issue_authkey(world: &mut World, intent: IssueAuthkey) {
    let calls = calls(world);
    defer(world, move |cx| {
        let env = cx.env();
        let uid = intent.uid;
        let Some(online) = env.login.locator.get(uid) else {
            return debug!("authkey for {uid}, who went offline, dropped");
        };
        let request = IssueAuthkeyReq {
            account_id: online.account.0,
            uid: uid.0,
            region: env.broker.scope().as_str().to_owned(),
            ..IssueAuthkeyReq::default()
        };
        let broker = env.broker.clone();
        calls.spawn_then(issue(broker, request, uid), move |cx, result| {
            on_authkey_issued(cx.world, &intent.ctx, &intent.req, result);
        });
    });
}

async fn issue(broker: Broker, request: IssueAuthkeyReq, uid: Uid) -> Result<String, Retcode> {
    let route = broker.route(&sdk::AUTHKEY_ISSUE);
    let context = Context::for_player(uid);
    match broker.request(&route, &request, &context).await {
        Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => Ok(rsp.authkey),
        Ok(rsp) => Err(Retcode(rsp.retcode)),
        Err(error) => {
            warn!("authkey for {uid} not issued: {error}");
            Err(Retcode::SVR_ERROR)
        }
    }
}
