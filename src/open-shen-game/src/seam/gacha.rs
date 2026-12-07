//! The gacha glue: the `AppendGachaRecords` and `IssueAuthkey` executors, calendar fetch, reload.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use open_shen_ecs::prelude::{PlayerPhase, Registrar, Resource, World};
use open_shen_feature_gacha::{
    AppendGachaRecords, IssueAuthkey, check_reload, on_authkey_issued, reload_banners,
};
use open_shen_resources::{GachaTables, LoadError, PackDir, ResourcesConfig};
use open_shen_transport::catalogue::{dbgate, sdk};
use open_shen_transport::proto::{AppendGachaRecordsReq, IssueAuthkeyReq};
use open_shen_transport::{Broker, Context};
use open_shen_types::{Retcode, Uid};
use tracing::{debug, warn};

use crate::multi::{calendar, calls};
use crate::runtime::{RuntimeEnv, defer};

/// The gacha tables `gacha reload` last read.
///
/// A world started later swaps them in at init.
#[derive(Resource, Clone, Default)]
pub struct GachaReload {
    /// `resources.path`, read again on each reload.
    pack: PathBuf,
    latest: Arc<Mutex<Option<Arc<GachaTables>>>>,
    /// Held across a whole reload, apart from `latest`, which a world starting mid-reload reads.
    running: Arc<Mutex<()>>,
}

impl GachaReload {
    pub(crate) fn new(pack: PathBuf) -> Self {
        Self {
            pack,
            latest: Arc::default(),
            running: Arc::default(),
        }
    }

    fn latest(&self) -> Option<Arc<GachaTables>> {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        latest.clone()
    }
}

/// Reads the pack's gacha tables again, checks them, then swaps them into every world.
///
/// Blocking, and one reload runs at a time. Returns the row count and the worlds swapped.
pub(crate) fn reload(env: &RuntimeEnv) -> Result<(usize, usize), String> {
    let _running = env
        .gacha
        .running
        .lock()
        .unwrap_or_else(PoisonError::into_inner);

    let config = ResourcesConfig { path: env.gacha.pack.clone() };
    let pack = PackDir::open(&config).map_err(|error| error.to_string())?;
    let tables = GachaTables::load(&pack).map_err(|errors| LoadError(errors).to_string())?;
    let rows = check_reload(&env.data, &tables).map_err(|error| error.to_string())?;
    let tables = Arc::new(tables);

    // Stored first, so a world starting during the loop below swaps them in at init.
    *env.gacha
        .latest
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(tables.clone());

    let runtime = tokio::runtime::Handle::current();
    let mut swapped = 0;
    for world in env.directory.handles() {
        let tables = tables.clone();
        let ran = runtime.block_on(world.run(move |cx| reload_banners(cx.world, tables)));
        match ran {
            Ok(reloaded) => swapped += usize::from(reloaded),
            Err(error) => debug!("gacha reload skipped a world: {error}"),
        }
    }

    Ok((rows, swapped))
}

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(append_records);
    r.on_intent(issue_authkey);
    r.init_world(|world, _| swap_in_reloaded(world));
    r.init_world(|world, _| calendar::refresh(world));
    // A sleeping world reused for a returning player missed every push since it slept.
    r.on_player(PlayerPhase::Spawned, |world, _| calendar::refresh(world));
}

/// A world started after a `gacha reload` serves the reloaded rows, not the pack's.
fn swap_in_reloaded(world: &mut World) {
    let reloaded = world
        .get_resource::<GachaReload>()
        .and_then(GachaReload::latest);
    if let Some(tables) = reloaded {
        reload_banners(world, tables);
    }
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

/// Answered on the world once sdk replies.
///
/// A player gone by then gets nothing.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::testing::{empty_registry, env};

    const PACK_MINIMAL: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
    );

    #[tokio::test]
    async fn a_reload_of_a_pack_without_banner_rows_refuses_and_stores_nothing() {
        let mut env = env(empty_registry());
        env.gacha = GachaReload::new(PACK_MINIMAL.into());

        let reloaded = reload(&env);

        let refused = Err("the banner schedule has no rows".to_owned());
        assert_eq!(reloaded, refused);
        assert!(env.gacha.latest().is_none());
    }
}
