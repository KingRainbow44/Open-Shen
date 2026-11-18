use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_bootstrap::ConfigDoc;
use open_shen_dispatch::{DispatchError, load_config, start};
use open_shen_proto::Message;
use open_shen_proto::game::{QueryCurrRegionHttpRsp, QueryRegionListHttpRsp};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{
    Endpoint, ListServersReq, ListServersRsp, ServerInfo, ServerStatus,
};
use open_shen_transport::{
    Broker, BrokerConfig, Delivery, FailStatus, Identity, InProcessBus, QueueGroup, Region, Scope,
    ServerId, Service, ServiceKind,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const CUR_REGION: &str = "/query_cur_region/dev?version=OSRELWin7.2.0&key_id=99";

/// What the fake node lists for `dev`; `None` fails every list request.
type Listed = Arc<Mutex<Option<Vec<ServerInfo>>>>;

struct Harness {
    router: Router,
    node: Listed,
    _background: JoinSet<Result<(), DispatchError>>,
    _shutdown: CancellationToken,
}

fn broker_config() -> BrokerConfig {
    toml::from_str("kind = \"in_process\"").unwrap()
}

async fn harness() -> Harness {
    harness_with("", "", "").await
}

/// Each key list lands in `[dispatch]`, `[dispatch.http]` and `[dispatch.regions.dev]`.
async fn harness_with(dispatch: &str, http: &str, region: &str) -> Harness {
    let keys = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys");
    let text = format!(
        "[dispatch]\n{dispatch}\n[dispatch.http]\nlisten = \"127.0.0.1:0\"\n{http}\n\
         [dispatch.regions.dev]\ntitle = \"Open Shen\"\naccept_versions = [\"7.2\"]\n{region}\n\
         [crypto]\nkeys_dir = {:?}\n",
        keys.display().to_string()
    );
    let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
    let bus = InProcessBus::new();
    let id = ServerId::new(1).unwrap();
    let identity = Identity::new(Scope::Global, ServiceKind::Dispatch, id).unwrap();
    let dispatch = Broker::in_process(&bus, identity, &broker_config());
    let dev = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(dev, ServiceKind::Node, id).unwrap();
    let node = Broker::in_process(&bus, identity, &broker_config());
    let listed = Listed::default();
    let route = node.route(&node::SERVER_LIST);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let service = node.serve(&route, group).await.unwrap();
    tokio::spawn(fake_node(service, listed.clone()));
    let shutdown = CancellationToken::new();
    let service = start(config, dispatch, shutdown.clone()).await.unwrap();
    Harness {
        router: service.router.layer(MockConnectInfo(proxy())),
        node: listed,
        _background: service.background,
        _shutdown: shutdown,
    }
}

/// Answers `R.node.server.list` in `dev` from `listed`, as node's queue group would.
async fn fake_node(mut service: Service<ListServersReq, ListServersRsp>, listed: Listed) {
    while let Some(request) = service.next().await {
        assert_eq!(request.message.kind, ServiceKind::Gate as u32);
        let servers = listed.lock().unwrap().clone();
        let answered = match servers {
            Some(servers) => {
                let reply = ListServersRsp {
                    servers,
                    ..ListServersRsp::default()
                };
                request.reply(&reply).await
            }
            None => request.fail(FailStatus::Unavailable, "node down").await,
        };
        answered.unwrap();
    }
}

fn list(harness: &Harness, servers: Option<Vec<ServerInfo>>) {
    *harness.node.lock().unwrap() = servers;
}

fn gate(address: &str) -> ServerInfo {
    let kcp = Endpoint {
        name: "kcp".into(),
        address: address.into(),
        ..Endpoint::default()
    };
    ServerInfo {
        kind: ServiceKind::Gate as u32,
        server_id: 1,
        endpoints: vec![kcp],
        status: ServerStatus::LIVE,
        ..ServerInfo::default()
    }
}

/// Lets the next gate list poll land; paused time never advances while a task is runnable.
async fn next_poll() {
    tokio::time::advance(Duration::from_secs(5)).await;
    settle().await;
}

fn proxy() -> SocketAddr {
    "10.0.0.2:40000".parse().unwrap()
}

async fn get(router: &Router, uri: &str) -> (StatusCode, Vec<u8>) {
    get_from(router, uri, "198.51.100.1").await
}

/// Every request comes from `proxy()`, forwarding for `client`.
async fn get_from(router: &Router, uri: &str, client: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::get(uri)
        .header("host", "127.0.0.1:8081")
        .header("x-forwarded-for", client);
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, body.to_vec())
}

/// Unsealed (`key_id` 99 is not loaded), so the content is plain base64.
async fn cur_region(router: &Router) -> QueryCurrRegionHttpRsp {
    cur_region_from(router, "198.51.100.1").await
}

async fn cur_region_from(router: &Router, client: &str) -> QueryCurrRegionHttpRsp {
    let (status, body) = get_from(router, CUR_REGION, client).await;
    assert_eq!(status, StatusCode::OK);
    let sealed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sealed["sign"], "");
    let content = STANDARD
        .decode(sealed["content"].as_str().unwrap())
        .unwrap();
    QueryCurrRegionHttpRsp::decode(&content).unwrap()
}

async fn settle() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_gates_node_lists_are_served_until_node_stops_listing_them() {
    let harness = harness().await;
    settle().await;
    assert_eq!(cur_region(&harness.router).await.retcode, -1);

    list(&harness, Some(vec![gate("10.0.0.1:22101")]));
    next_poll().await;
    let rsp = cur_region(&harness.router).await;
    assert_eq!(rsp.retcode, 0);
    assert_eq!(rsp.region_info.unwrap().gateserver_ip, "10.0.0.1");

    list(&harness, Some(Vec::new()));
    next_poll().await;
    assert_eq!(cur_region(&harness.router).await.retcode, -1);
}

#[tokio::test(start_paused = true)]
async fn a_failing_node_keeps_its_last_list_until_node_would_have_aged_it_out() {
    let harness = harness().await;
    list(&harness, Some(vec![gate("10.0.0.1:22101")]));
    settle().await;
    assert_eq!(cur_region(&harness.router).await.retcode, 0);
    list(&harness, None);
    next_poll().await;
    next_poll().await;
    assert_eq!(cur_region(&harness.router).await.retcode, 0);
    next_poll().await;
    assert_eq!(cur_region(&harness.router).await.retcode, -1);

    list(&harness, Some(vec![gate("10.0.0.1:22101")]));
    next_poll().await;
    assert_eq!(cur_region(&harness.router).await.retcode, 0);
    list(&harness, None);
    next_poll().await;
    next_poll().await;
    assert_eq!(cur_region(&harness.router).await.retcode, 0);
}

#[tokio::test(start_paused = true)]
async fn the_region_list_names_the_region_on_the_request_host() {
    let harness = harness().await;
    let (status, body) = get(&harness.router, "/query_region_list?version=OSRELWin7.2.0").await;
    assert_eq!(status, StatusCode::OK);
    let rsp = QueryRegionListHttpRsp::decode(&STANDARD.decode(body).unwrap()).unwrap();
    let dev = &rsp.region_list[0];
    assert_eq!(
        dev.dispatch_url,
        "http://127.0.0.1:8081/query_cur_region/dev"
    );
    let (status, body) = get(&harness.router, "/query_security_file").await;
    assert_eq!((status, body.len()), (StatusCode::OK, 0));
    let (status, _) = get(&harness.router, "/healthz").await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get(&harness.router, "/query_gateway").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test(start_paused = true)]
async fn the_stop_window_admits_the_client_a_trusted_proxy_names() {
    let window = "[dispatch.regions.dev.stop_server]\nbegin = 0\nend = 4000000000\n\
                  allow_ips = [\"203.0.113.9\"]\n";
    let trusted = harness_with("", "trusted_proxies = [\"10.0.0.0/8\"]", window).await;
    list(&trusted, Some(vec![gate("10.0.0.1:22101")]));
    settle().await;
    assert_eq!(
        cur_region_from(&trusted.router, "203.0.113.9")
            .await
            .retcode,
        0
    );
    assert_eq!(
        cur_region_from(&trusted.router, "198.51.100.1")
            .await
            .retcode,
        11
    );

    let direct = harness_with("", "", window).await;
    list(&direct, Some(vec![gate("10.0.0.1:22101")]));
    settle().await;
    assert_eq!(
        cur_region_from(&direct.router, "203.0.113.9").await.retcode,
        11
    );
}

#[tokio::test(start_paused = true)]
async fn query_cur_region_is_limited_per_client_address() {
    let harness = harness_with(
        "cur_region_limit_per_minute = 2",
        "trusted_proxies = [\"10.0.0.0/8\"]",
        "",
    )
    .await;
    for _ in 0..2 {
        let (status, _) = get_from(&harness.router, CUR_REGION, "203.0.113.9").await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _) = get_from(&harness.router, CUR_REGION, "203.0.113.9").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _) = get_from(&harness.router, CUR_REGION, "203.0.113.10").await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::advance(Duration::from_secs(60)).await;
    let (status, _) = get_from(&harness.router, CUR_REGION, "203.0.113.9").await;
    assert_eq!(status, StatusCode::OK);
}
