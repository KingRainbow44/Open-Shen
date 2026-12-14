//! The gacha glue: the `AppendGachaRecords` and `IssueAuthkey` executors, calendar fetch, reload.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use open_shen_ecs::prelude::{PlayerPhase, Registrar, Resource, World};
use open_shen_feature_gacha::{
    AppendGachaRecords, IssueAuthkey, check_reload, on_authkey_issued, reload_banners,
};
use open_shen_resources::{GachaTables, LoadError, PackDir, ResourcesConfig};
use open_shen_transport::catalogue::{dbgate, game, node, sdk};
use open_shen_transport::proto::{
    AppendGachaRecordsReq, GachaReloadReq, GachaReloadRsp, IssueAuthkeyReq, ListServersReq,
};
use open_shen_transport::{Broker, BrokerError, Context, Delivery, ServerId, ServiceKind};
use open_shen_types::{Retcode, Uid};
use tokio::task::JoinSet;
use tokio::time::Duration;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::multi::{calendar, calls};
use crate::runtime::{RuntimeEnv, defer};

const LIST_TIMEOUT: Duration = Duration::from_secs(2);
/// Waited on each game; with `LIST_TIMEOUT`, it fits the console's default 10 s reply timeout.
const RELOAD_TIMEOUT: Duration = Duration::from_secs(6);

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

/// One game's answer to `gacha.reload`: the rows it read, or why it kept the old tables.
pub(crate) type GameReload = (ServerId, Result<usize, String>);

/// Answers this game's `gacha.reload` until `stop`, one reload at a time.
pub(crate) async fn serve_reloads(
    env: &RuntimeEnv,
    stop: CancellationToken,
) -> Result<(), BrokerError> {
    let route = env
        .broker
        .route_to(&game::GACHA_RELOAD, env.broker.identity().id);
    let mut requests = env.broker.serve(&route, Delivery::Fanout).await?;
    let env = env.clone();
    tokio::spawn(async move {
        loop {
            let request = tokio::select! {
                () = stop.cancelled() => break,
                Some(request) = requests.next() => request,
            };

            let rsp = answer_reload(env.clone()).await;
            if let Err(error) = request.reply(&rsp).await {
                debug!("gacha reload reply dropped: {error}");
            }
        }
    });

    Ok(())
}

async fn answer_reload(env: RuntimeEnv) -> GachaReloadRsp {
    let reloaded = tokio::task::spawn_blocking(move || reload(&env)).await;
    match reloaded.unwrap_or_else(|error| Err(error.to_string())) {
        Ok((rows, worlds)) => {
            info!("gacha reload read {rows} banner rows into {worlds} worlds");
            GachaReloadRsp {
                retcode: Retcode::SUCC.0,
                rows: u32::try_from(rows).unwrap_or(u32::MAX),
                ..GachaReloadRsp::default()
            }
        }
        Err(reason) => {
            warn!("gacha reload kept the old tables: {reason}");
            GachaReloadRsp {
                retcode: Retcode::FAIL.0,
                reason,
                ..GachaReloadRsp::default()
            }
        }
    }
}

/// Asks every game of the region, this one included, to reload its gacha tables.
///
/// Blocking. One answer per game, lowest id first.
pub(crate) fn reload_region(env: &RuntimeEnv) -> Vec<GameReload> {
    let runtime = tokio::runtime::Handle::current();
    runtime.block_on(ask_games(env.broker.clone()))
}

async fn ask_games(broker: Broker) -> Vec<GameReload> {
    let mut asking = JoinSet::new();
    for game in region_games(&broker).await {
        let broker = broker.clone();
        asking.spawn(async move {
            let route = broker.route_to(&game::GACHA_RELOAD, game);
            let request = GachaReloadReq::default();
            let context = Context::new_trace();
            let asked = broker
                .request_with_timeout(&route, &request, &context, RELOAD_TIMEOUT)
                .await;
            let answer = match asked {
                Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => Ok(rsp.rows as usize),
                Ok(rsp) => Err(rsp.reason),
                Err(error) => Err(error.to_string()),
            };

            (game, answer)
        });
    }

    let mut answers = asking.join_all().await;
    answers.sort_by_key(|(game, _)| *game);

    answers
}

/// The games node lists, and this one, which node may not list yet.
async fn region_games(broker: &Broker) -> Vec<ServerId> {
    let request = ListServersReq {
        kind: u32::from(ServiceKind::Game as u8),
        ..ListServersReq::default()
    };
    let route = broker.route(&node::SERVER_LIST);
    let listed = broker
        .request_with_timeout(&route, &request, &Context::new_trace(), LIST_TIMEOUT)
        .await;
    let mut games: Vec<ServerId> = match listed {
        Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => rsp
            .servers
            .iter()
            .filter_map(|server| ServerId::new(server.server_id))
            .collect(),
        Ok(rsp) => {
            warn!(
                "gacha reload reaches only this game: node answered retcode {}",
                rsp.retcode
            );
            Vec::new()
        }
        Err(error) => {
            warn!("gacha reload reaches only this game: {error}");
            Vec::new()
        }
    };
    games.push(broker.identity().id);
    games.sort();
    games.dedup();

    games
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
    async fn a_region_reload_reaches_this_game_through_the_broker() {
        let mut env = env(empty_registry());
        env.gacha = GachaReload::new(PACK_MINIMAL.into());
        serve_reloads(&env, CancellationToken::new()).await.unwrap();

        let region = env.clone();
        let answers = tokio::task::spawn_blocking(move || reload_region(&region));

        let refused = Err("the banner schedule has no rows".to_owned());
        let own = env.broker.identity().id;
        assert_eq!(answers.await.unwrap(), [(own, refused)]);
    }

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
