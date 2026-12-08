//! The co-op subjects this game serves: applies and match joins to its hosts, results, homes.

use open_shen_transport::catalogue::game;
use open_shen_transport::proto::{
    DropHomeNotify, HomeEnterReq, HomeEnterRsp, HomeOwnerFactsReq, HomeOwnerFactsRsp, MpApplyReq,
    MpApplyResultNotify, MpApplyRsp, MpMatchJoinReq, MpMatchJoinRsp,
};
use open_shen_transport::{BrokerError, Delivery, Service, Subscription};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::{debug, warn};

use super::apply::matchjoin;
use super::{apply, home};
use crate::runtime::RuntimeEnv;

pub struct CoopService {
    task: JoinHandle<()>,
    stop: CancellationToken,
}

struct Subjects {
    applies: Service<MpApplyReq, MpApplyRsp>,
    results: Subscription<MpApplyResultNotify>,
    match_joins: Service<MpMatchJoinReq, MpMatchJoinRsp>,
    drops: Subscription<DropHomeNotify>,
    enters: Service<HomeEnterReq, HomeEnterRsp>,
    owner_facts: Service<HomeOwnerFactsReq, HomeOwnerFactsRsp>,
}

/// Subscribes before returning, so an apply sent once it returns is served.
pub async fn start(env: &RuntimeEnv) -> Result<CoopService, BrokerError> {
    let broker = &env.broker;
    let id = broker.identity().id;
    let applies = broker.route_to(&game::MP_APPLY, id);
    let results = broker.topic_to(&game::MP_APPLY_RESULT, id);
    let match_joins = broker.route_to(&game::MP_MATCH_JOIN, id);
    let drops = broker.topic_to(&game::HOME_DROP, id);
    let enters = broker.route_to(&game::HOME_ENTER, id);
    let owner_facts = broker.route_to(&game::HOME_OWNER_FACTS, id);
    let subjects = Subjects {
        applies: broker.serve(&applies, Delivery::Fanout).await?,
        results: broker.subscribe(&results, Delivery::Fanout).await?,
        match_joins: broker.serve(&match_joins, Delivery::Fanout).await?,
        drops: broker.subscribe(&drops, Delivery::Fanout).await?,
        enters: broker.serve(&enters, Delivery::Fanout).await?,
        owner_facts: broker.serve(&owner_facts, Delivery::Fanout).await?,
    };

    let stop = CancellationToken::new();
    let task = tokio::spawn(serve(env.clone(), subjects, stop.clone()));

    Ok(CoopService { task, stop })
}

impl CoopService {
    /// Stops taking new messages and waits for those in flight.
    pub async fn stop(self) {
        self.stop.cancel();
        if let Err(error) = self.task.await {
            warn!("co-op service ended abnormally: {error}");
        }
    }
}

async fn serve(env: RuntimeEnv, mut subjects: Subjects, stop: CancellationToken) {
    let tasks = TaskTracker::new();
    loop {
        let env = env.clone();
        tokio::select! {
            () = stop.cancelled() => break,
            Some(request) = subjects.applies.next() => {
                tasks.spawn(async move {
                    let reply = apply::serve_apply(&env, request.message.clone()).await;
                    if let Err(error) = request.reply(&reply).await {
                        debug!("apply reply dropped: {error}");
                    }
                });
            }

            Some(result) = subjects.results.next() => {
                tasks.spawn(async move { apply::deliver(&env, result.message).await });
            }

            Some(request) = subjects.match_joins.next() => {
                tasks.spawn(async move {
                    let reply = matchjoin::serve_match_join(&env, request.message.clone()).await;
                    if let Err(error) = request.reply(&reply).await {
                        debug!("match join reply dropped: {error}");
                    }
                });
            }

            Some(drop) = subjects.drops.next() => {
                tasks.spawn(async move { home::on_drop(&env, drop.message).await });
            }

            Some(request) = subjects.enters.next() => {
                tasks.spawn(async move {
                    let reply = home::serve_enter(&env, request.message.clone()).await;
                    if let Err(error) = request.reply(&reply).await {
                        debug!("home enter reply dropped: {error}");
                    }
                });
            }

            Some(request) = subjects.owner_facts.next() => {
                tasks.spawn(async move {
                    let reply = home::serve_owner_facts(&env, request.message.clone()).await;
                    if let Err(error) = request.reply(&reply).await {
                        debug!("home owner facts reply dropped: {error}");
                    }
                });
            }
        }
    }

    tasks.close();
    tasks.wait().await;
}
