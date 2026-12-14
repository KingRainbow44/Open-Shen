use open_shen_bootstrap::{HttpServeError, HttpService, serve_http};
use open_shen_dispatch::{DispatchConfig, DispatchError};
use open_shen_sdk::{SdkConfig, SdkError};
use open_shen_transport::Broker;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::BoxError;

#[derive(Debug, thiserror::Error)]
pub(super) enum EdgeError {
    #[error("sdk: {0}")]
    Sdk(#[from] SdkError),
    #[error("dispatch: {0}")]
    Dispatch(#[from] DispatchError),
}

/// Dispatch's routes on sdk's listener, its `/healthz` the one served, closes `dispatch_broker`.
pub(super) async fn serve_sdk_with_dispatch(
    sdk: SdkConfig,
    sdk_broker: Broker,
    dispatch: DispatchConfig,
    dispatch_broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), BoxError> {
    let served = async {
        let sdk = open_shen_sdk::start(sdk, sdk_broker, shutdown.clone()).await;
        let sdk = sdk.map_err(EdgeError::from)?;
        let dispatch =
            open_shen_dispatch::start(dispatch, dispatch_broker.clone(), shutdown.clone());
        let dispatch = dispatch.await.map_err(EdgeError::from)?;
        let service = merge(sdk, dispatch, &shutdown);
        serve_http(service, shutdown.clone())
            .await
            .map_err(|error| -> BoxError {
                match error {
                    HttpServeError::Background(error) => error.into(),
                    other => other.into(),
                }
            })
    };

    let served = served.await;
    if let Err(error) = dispatch_broker.close().await {
        warn!("broker close: {error}");
    }

    served
}

fn merge(
    sdk: HttpService<SdkError>,
    dispatch: HttpService<DispatchError>,
    shutdown: &CancellationToken,
) -> HttpService<EdgeError> {
    let mut background = JoinSet::new();
    background.spawn(join_into(sdk.background, shutdown.clone()));
    background.spawn(join_into(dispatch.background, shutdown.clone()));

    HttpService {
        listen: sdk.listen,
        // Only reaches routes already in the router, so dispatch's get it here.
        router: sdk
            .router
            .merge(dispatch.router)
            .method_not_allowed_fallback(open_shen_sdk::http::unknown),
        background,
    }
}

/// `serve_http`'s rule for one server's tasks: before `shutdown` the first error ends them all.
async fn join_into<E>(
    mut tasks: JoinSet<Result<(), E>>,
    shutdown: CancellationToken,
) -> Result<(), EdgeError>
where
    E: 'static,
    EdgeError: From<E>,
{
    let mut first = Ok(());
    while let Some(joined) = tasks.join_next().await {
        let ended = match joined {
            Ok(ended) => ended,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => continue,
        };

        let Err(error) = ended else { continue };
        // Returning drops `tasks`, which aborts the rest, as `serve_http` does to its own.
        if !shutdown.is_cancelled() {
            return Err(error.into());
        }

        first = first.and(Err(error.into()));
    }

    first
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use open_shen_bootstrap::ConfigDoc;
    use open_shen_transport::{BrokerConfig, Identity, InProcessBus, Scope, ServerId, ServiceKind};
    use tokio::time::{sleep, timeout};

    use super::*;

    const WAIT: Duration = Duration::from_secs(30);

    fn lost(why: &str) -> SdkError {
        SdkError::Turnstile(why.to_owned())
    }

    #[tokio::test(start_paused = true)]
    async fn before_shutdown_the_first_failure_ends_the_rest_at_once() {
        let mut tasks = JoinSet::new();
        tasks.spawn(pending::<Result<(), SdkError>>());
        tasks.spawn(async { Err(lost("store")) });

        let joined = timeout(WAIT, join_into(tasks, CancellationToken::new())).await;

        let joined = joined.expect("the failure ends the join at once");
        assert!(matches!(joined, Err(EdgeError::Sdk(SdkError::Turnstile(why))) if why == "store"));
    }

    #[tokio::test(start_paused = true)]
    async fn after_shutdown_every_task_is_joined_and_the_first_failure_wins() {
        let finished = Arc::new(AtomicBool::new(false));
        let mut tasks = JoinSet::new();
        let late = finished.clone();
        tasks.spawn(async move {
            sleep(Duration::from_secs(1)).await;
            late.store(true, Ordering::Relaxed);
            Err(lost("second"))
        });

        tasks.spawn(async { Err(lost("first")) });
        let shutdown = CancellationToken::new();
        shutdown.cancel();

        let joined = timeout(WAIT, join_into(tasks, shutdown)).await;

        let joined = joined.expect("every task ends");
        assert!(finished.load(Ordering::Relaxed));
        assert!(matches!(joined, Err(EdgeError::Sdk(SdkError::Turnstile(why))) if why == "first"));
    }

    struct Edge {
        base: String,
        client: reqwest::Client,
    }

    impl Edge {
        async fn get(&self, path: &str) -> (u16, String) {
            let reply = self.client.get(format!("{}{path}", self.base)).send().await;
            let reply = reply.unwrap();

            (reply.status().as_u16(), reply.text().await.unwrap())
        }

        async fn post(&self, path: &str, body: serde_json::Value) -> serde_json::Value {
            let url = format!("{}{path}", self.base);
            let request = self
                .client
                .post(url)
                .header("x-rpc-device_id", "e2e-device");
            let reply = request.body(body.to_string()).send().await.unwrap();
            assert_eq!(reply.status().as_u16(), 200, "{path}");

            serde_json::from_str(&reply.text().await.unwrap()).unwrap()
        }
    }

    fn free_address() -> std::net::SocketAddr {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap()
    }

    fn broker(bus: &InProcessBus, kind: ServiceKind) -> Broker {
        let identity = Identity::new(Scope::Global, kind, ServerId::new(1).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();

        Broker::in_process(bus, identity, &config)
    }

    async fn connected(address: std::net::SocketAddr) {
        for _ in 0..200 {
            if tokio::net::TcpStream::connect(address).await.is_ok() {
                return;
            }
            sleep(Duration::from_millis(25)).await;
        }

        panic!("the merged listener never bound {address}");
    }

    #[tokio::test]
    async fn the_client_login_sequence_runs_over_http_on_the_merged_listener() {
        let listen = free_address();
        let keys = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/keys");
        let text = format!(
            "[sdk]\nauto_create = true\npassword_transport = \"rsa_or_plain\"\n\
             [sdk.http]\nlisten = \"{listen}\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
             [dispatch.http]\nlisten = \"{listen}\"\n\
             [dispatch.regions.dev]\ntitle = \"Open Shen\"\naccept_versions = [\"7.2\", \"7.3\"]\n\
             [broker]\nkind = \"in_process\"\n[crypto]\nkeys_dir = {:?}\n",
            keys.display().to_string()
        );
        let doc = ConfigDoc::from_parts(&text, Vec::new()).unwrap();
        let sdk = open_shen_sdk::load_config(&doc).unwrap();
        let dispatch = open_shen_dispatch::load_config(&doc).unwrap();
        let bus = InProcessBus::new();
        let (sdk_broker, dispatch_broker) = (
            broker(&bus, ServiceKind::Sdk),
            broker(&bus, ServiceKind::Dispatch),
        );
        let shutdown = CancellationToken::new();
        let served = tokio::spawn(serve_sdk_with_dispatch(
            sdk,
            sdk_broker,
            dispatch,
            dispatch_broker,
            shutdown.clone(),
        ));
        connected(listen).await;
        let edge = Edge {
            base: format!("http://{listen}"),
            client: reqwest::Client::new(),
        };

        let config = "/hk4e_global/combo/granter/api/getConfig?app_id=4&channel_id=1&client_type=3";
        let (status, body) = edge.get(config).await;
        assert_eq!(status, 200);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["retcode"], 0);
        assert!(body["data"]["protocol"].is_boolean());

        let compare = serde_json::json!({
            "app_id": 4, "channel_id": 1, "language": "en", "major": 7, "minimum": 0,
        });

        let compare = edge
            .post(
                "/hk4e_global/combo/granter/api/compareProtocolVersion",
                compare,
            )
            .await;
        assert_eq!(compare["retcode"], 0);

        let login = serde_json::json!({
            "account": "traveler", "password": "hunter2 hunter2", "is_crypto": false,
        });

        let login = edge.post("/hk4e_global/mdk/shield/api/login", login).await;
        assert_eq!(login["retcode"], 0, "{login}");
        let uid = login["data"]["account"]["uid"].as_str().unwrap();
        let token = login["data"]["account"]["token"].as_str().unwrap();

        let data = serde_json::json!({ "uid": uid, "token": token, "guest": false }).to_string();
        let combo = serde_json::json!({
            "app_id": 4, "channel_id": 1, "data": data, "device": "e2e-device", "sign": "",
        });

        let combo = edge
            .post("/hk4e_global/combo/granter/login/v2/login", combo)
            .await;
        assert_eq!(combo["retcode"], 0, "{combo}");
        assert_eq!(combo["data"]["open_id"], uid);
        assert!(!combo["data"]["combo_token"].as_str().unwrap().is_empty());

        let (status, list) = edge.get("/query_region_list?version=OSRELWin7.2.0").await;
        assert_eq!(status, 200);
        assert!(!list.is_empty());
        let cur = "/query_cur_region/dev?version=OSRELWin7.2.0&key_id=99";
        let (status, cur) = edge.get(cur).await;
        assert_eq!(status, 200);
        let cur: serde_json::Value = serde_json::from_str(&cur).unwrap();
        assert!(cur["content"].is_string());
        let (status, list) = edge.get("/query_region_list?version=OSRELWin7.3.0").await;
        assert_eq!(status, 200);
        assert!(!list.is_empty());
        let cur = "/query_cur_region/dev?version=OSRELWin7.3.0&key_id=99";
        let (status, cur) = edge.get(cur).await;
        assert_eq!(status, 200);
        let cur: serde_json::Value = serde_json::from_str(&cur).unwrap();
        assert!(cur["content"].is_string());

        let (status, _) = edge.get("/hk4e_global/mdk/guest/guest/v2/login").await;
        assert_eq!(status, 404);
        let wrong_method = edge.client.post(format!("{}/query_region_list", edge.base));
        let wrong_method = wrong_method.send().await.unwrap().status().as_u16();
        assert_eq!(wrong_method, 404);
        shutdown.cancel();
        let served = timeout(WAIT, served).await.unwrap().unwrap();
        assert!(served.is_ok(), "{served:?}");
    }
}
