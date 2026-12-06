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
use open_shen_dispatch::{DispatchConfig, DispatchError, load_config, start};
use open_shen_proto::Message;
use open_shen_proto::game::query_curr_region_http_rsp::Detail;
use open_shen_proto::game::{QueryCurrRegionHttpRsp, QueryRegionListHttpRsp};
use open_shen_transport::catalogue::{node, sdk};
use open_shen_transport::proto::{
    Endpoint, HeartbeatResult, ListServersReq, ListServersRsp, ListSettingsReq, ListSettingsRsp,
    RegisterServerReq, RegisterServerRsp, ServerHeartbeatReq, ServerHeartbeatRsp, ServerInfo,
    ServerStatus, Setting, SettingChangedNotify, UnregisterServerNotify,
};
use open_shen_transport::{
    Broker, BrokerConfig, Context, Delivery, FailStatus, Identity, InProcessBus, QueueGroup,
    Region, Scope, ServerId, Service, ServiceKind, Subscription,
};
use open_shen_types::Retcode;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const CUR_REGION: &str = "/query_cur_region/dev?version=OSRELWin7.2.0&key_id=99";

const WAIT: Duration = Duration::from_secs(30);

/// What the fake node lists for `dev`; `None` fails every list request.
type Listed = Arc<Mutex<Option<Vec<ServerInfo>>>>;

/// What the fake sdk lists under `maintenance/`; `None` fails every list request.
type Settings = Arc<Mutex<Option<Vec<Setting>>>>;

struct Harness {
    router: Router,
    node: Listed,
    sdk: Settings,
    sdk_broker: Broker,
    _background: JoinSet<Result<(), DispatchError>>,
    _shutdown: CancellationToken,
}

fn broker_config() -> BrokerConfig {
    toml::from_str("kind = \"in_process\"").unwrap()
}

fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
    let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
    Broker::in_process(bus, identity, &broker_config())
}

fn region_scope(name: &str) -> Scope {
    Scope::Region(Region::new(name).unwrap())
}

async fn harness() -> Harness {
    harness_with("", "", "", Some(Vec::new())).await
}

/// Each key list lands in `[dispatch]`, `[dispatch.http]` and `[dispatch.regions.dev]`.
fn config(dispatch: &str, http: &str, region: &str) -> DispatchConfig {
    let keys = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys");
    let text = format!(
        "[dispatch]\n{dispatch}\n[dispatch.http]\nlisten = \"127.0.0.1:0\"\n{http}\n\
         [dispatch.regions.dev]\ntitle = \"Open Shen\"\naccept_versions = [\"7.2\"]\n{region}\n\
         [crypto]\nkeys_dir = {:?}\n[broker]\nkind = \"in_process\"\n",
        keys.display().to_string()
    );
    load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap()
}

/// `settings` is what the fake sdk lists from the first request on.
async fn harness_with(
    dispatch: &str,
    http: &str,
    region: &str,
    settings: Option<Vec<Setting>>,
) -> Harness {
    harness_from(config(dispatch, http, region), settings).await
}

async fn harness_from(config: DispatchConfig, settings: Option<Vec<Setting>>) -> Harness {
    let bus = InProcessBus::new();
    let dispatch = broker(&bus, Scope::Global, ServiceKind::Dispatch);
    let node = broker(&bus, region_scope("dev"), ServiceKind::Node);
    let listed = Listed::default();
    let route = node.route(&node::SERVER_LIST);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let service = node.serve(&route, group).await.unwrap();
    tokio::spawn(fake_node(service, listed.clone()));
    let sdk_broker = broker(&bus, Scope::Global, ServiceKind::Sdk);
    let sdk = Settings::new(Mutex::new(settings));
    let route = sdk_broker.route(&sdk::SETTING_LIST);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Sdk));
    let service = sdk_broker.serve(&route, group).await.unwrap();
    tokio::spawn(fake_sdk(service, sdk.clone()));
    let shutdown = CancellationToken::new();
    let service = start(config, dispatch, shutdown.clone()).await.unwrap();
    Harness {
        router: service.router.layer(MockConnectInfo(proxy())),
        node: listed,
        sdk,
        sdk_broker,
        _background: service.background,
        _shutdown: shutdown,
    }
}

/// Answers `G.sdk.setting.list` from `listed`, as sdk's queue group would.
async fn fake_sdk(mut service: Service<ListSettingsReq, ListSettingsRsp>, listed: Settings) {
    while let Some(request) = service.next().await {
        assert_eq!(request.message.prefix, "maintenance/");
        let settings = listed.lock().unwrap().clone();
        let answered = match settings {
            Some(settings) => {
                let reply = ListSettingsRsp {
                    settings,
                    ..ListSettingsRsp::default()
                };
                request.reply(&reply).await
            }
            None => request.fail(FailStatus::Unavailable, "sdk down").await,
        };
        answered.unwrap();
    }
}

fn setting(key: &str, value_json: &str) -> Setting {
    Setting {
        key: key.into(),
        value_json: value_json.into(),
        ..Setting::default()
    }
}

/// Publishes on `G.sdk.setting.changed` as sdk does after a put or a delete.
async fn change(harness: &Harness, key: &str, value_json: &str) {
    let route = harness.sdk_broker.topic(&sdk::SETTING_CHANGED);
    let notify = SettingChangedNotify {
        setting: Some(setting(key, value_json)),
        ..SettingChangedNotify::default()
    };
    let context = Context::default();
    let published = harness.sdk_broker.publish(&route, &notify, &context);
    published.await.unwrap();
    settle().await;
}

fn stop_message(rsp: &QueryCurrRegionHttpRsp) -> &str {
    match &rsp.detail {
        Some(Detail::StopServer(info)) => &info.content_msg,
        other => panic!("expected a stop-server answer, got {other:?}"),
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
async fn a_7_2_client_where_only_7_1_is_accepted_reaches_the_force_update() {
    let mut config = config("", "", "force_update_url = \"https://example.org/update\"");
    config.regions.get_mut("dev").unwrap().accept_versions = vec!["7.1".into()];
    let harness = harness_from(config, Some(Vec::new())).await;

    let (status, body) = get(&harness.router, "/query_region_list?version=OSRELWin7.2.0").await;
    assert_eq!(status, StatusCode::OK);
    let list = QueryRegionListHttpRsp::decode(&STANDARD.decode(body).unwrap()).unwrap();
    assert_eq!(list.retcode, Retcode::SUCC.0);
    let url = &list.region_list[0].dispatch_url;
    let path = url.strip_prefix("http://127.0.0.1:8081").unwrap();

    let uri = format!("{path}?version=OSRELWin7.2.0&key_id=99");
    let (status, body) = get(&harness.router, &uri).await;
    assert_eq!(status, StatusCode::OK);
    let sealed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let content = STANDARD
        .decode(sealed["content"].as_str().unwrap())
        .unwrap();
    let rsp = QueryCurrRegionHttpRsp::decode(&content).unwrap();
    assert_eq!(rsp.retcode, Retcode::CLIENT_FORCE_UPDATE.0);
    let Some(Detail::ForceUpdate(info)) = rsp.detail else {
        panic!("expected a force update, got {:?}", rsp.detail);
    };
    assert_eq!(info.force_update_url, "https://example.org/update");
}

#[tokio::test(start_paused = true)]
async fn the_stop_window_admits_the_client_a_trusted_proxy_names() {
    let window = "[dispatch.regions.dev.stop_server]\nbegin = 0\nend = 4000000000\n\
                  allow_ips = [\"203.0.113.9\"]\n";
    let trusted = harness_with("", "trusted_proxies = [\"10.0.0.0/8\"]", window, None).await;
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

    let direct = harness_with("", "", window, None).await;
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
        None,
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

const RUNTIME: &str = r#"{"begin": 0, "end": 4000000000, "message": "runtime"}"#;

#[tokio::test(start_paused = true)]
async fn a_window_sdk_lists_at_start_stops_the_region_until_a_change_clears_it() {
    let listed = vec![setting("maintenance/dev", RUNTIME)];
    let harness = harness_with("", "", "", Some(listed)).await;
    list(&harness, Some(vec![gate("10.0.0.1:22101")]));
    settle().await;
    let rsp = cur_region(&harness.router).await;
    assert_eq!(rsp.retcode, Retcode::STOP_SERVER.0);
    assert_eq!(stop_message(&rsp), "runtime");

    change(&harness, "maintenance/dev", "").await;
    assert_eq!(cur_region(&harness.router).await.retcode, 0);
}

#[tokio::test(start_paused = true)]
async fn a_window_sdk_publishes_stops_the_region_before_the_next_list() {
    let harness = harness().await;
    list(&harness, Some(vec![gate("10.0.0.1:22101")]));
    settle().await;
    assert_eq!(cur_region(&harness.router).await.retcode, 0);

    change(&harness, "maintenance/dev", RUNTIME).await;
    let rsp = cur_region(&harness.router).await;
    assert_eq!(rsp.retcode, Retcode::STOP_SERVER.0);
    assert_eq!(stop_message(&rsp), "runtime");
}

#[tokio::test(start_paused = true)]
async fn a_failed_list_keeps_the_windows_sdk_listed_last() {
    let listed = vec![setting("maintenance/dev", RUNTIME)];
    let harness = harness_with("", "", "", Some(listed)).await;
    list(&harness, Some(vec![gate("10.0.0.1:22101")]));
    settle().await;
    assert_eq!(stop_message(&cur_region(&harness.router).await), "runtime");

    *harness.sdk.lock().unwrap() = None;
    tokio::time::advance(Duration::from_secs(60)).await;
    settle().await;
    let rsp = cur_region(&harness.router).await;
    assert_eq!(rsp.retcode, Retcode::STOP_SERVER.0);
    assert_eq!(stop_message(&rsp), "runtime");
}

#[tokio::test(start_paused = true)]
async fn with_sdk_down_at_start_the_config_window_serves_until_sdk_lists_its_own() {
    let window = "[dispatch.regions.dev.stop_server]\nbegin = 0\nend = 4000000000\n\
                  message = \"config\"\n";
    let harness = harness_with("", "", window, None).await;
    list(&harness, Some(vec![gate("10.0.0.1:22101")]));
    settle().await;
    assert_eq!(stop_message(&cur_region(&harness.router).await), "config");

    *harness.sdk.lock().unwrap() = Some(vec![setting("maintenance/dev", RUNTIME)]);
    tokio::time::advance(Duration::from_secs(59)).await;
    settle().await;
    assert_eq!(stop_message(&cur_region(&harness.router).await), "config");
    tokio::time::advance(Duration::from_secs(1)).await;
    settle().await;
    assert_eq!(stop_message(&cur_region(&harness.router).await), "runtime");

    change(&harness, "maintenance/dev", "").await;
    assert_eq!(stop_message(&cur_region(&harness.router).await), "config");
}

struct FakeNode {
    register: Service<RegisterServerReq, RegisterServerRsp>,
    heartbeat: Service<ServerHeartbeatReq, ServerHeartbeatRsp>,
    unregister: Subscription<UnregisterServerNotify>,
}

impl FakeNode {
    async fn new(bus: &InProcessBus, region: &str) -> Self {
        let node = broker(bus, region_scope(region), ServiceKind::Node);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let register = node.route(&node::SERVER_REGISTER);
        let heartbeat = node.route(&node::SERVER_HEARTBEAT);
        let unregister = node.topic(&node::SERVER_UNREGISTER);
        Self {
            register: node.serve(&register, group()).await.unwrap(),
            heartbeat: node.serve(&heartbeat, group()).await.unwrap(),
            unregister: node.subscribe(&unregister, group()).await.unwrap(),
        }
    }

    /// The registering server's kind and scope, after checking it listed nothing.
    async fn accept_register(&mut self) -> (ServiceKind, Scope) {
        let request = timeout(WAIT, self.register.next()).await.unwrap().unwrap();
        assert!(request.message.endpoints.is_empty() && request.message.commands.is_empty());
        let sender = (request.sender.kind, request.sender.scope.clone());
        let reply = RegisterServerRsp {
            retcode: Retcode::SUCC.0,
            node_incarnation: 7,
            ..RegisterServerRsp::default()
        };
        request.reply(&reply).await.unwrap();
        sender
    }

    async fn answer_heartbeat(&mut self, result: HeartbeatResult) {
        let request = timeout(WAIT, self.heartbeat.next()).await.unwrap().unwrap();
        let reply = ServerHeartbeatRsp {
            retcode: Retcode::SUCC.0,
            result,
            node_incarnation: 7,
            ..ServerHeartbeatRsp::default()
        };
        request.reply(&reply).await.unwrap();
    }
}

async fn start_in(
    bus: &InProcessBus,
    region: &str,
) -> (JoinSet<Result<(), DispatchError>>, CancellationToken) {
    let dispatch = broker(bus, Scope::Global, ServiceKind::Dispatch);
    let shutdown = CancellationToken::new();
    let service = start(config("", "", region), dispatch, shutdown.clone())
        .await
        .unwrap();
    (service.background, shutdown)
}

#[tokio::test(start_paused = true)]
async fn dispatch_registers_and_heartbeats_with_the_node_of_each_configured_region() {
    let bus = InProcessBus::new();
    let mut dev = FakeNode::new(&bus, "dev").await;
    let mut eu = FakeNode::new(&bus, "eu").await;
    let eu_region = "[dispatch.regions.eu]\ntitle = \"EU\"\naccept_versions = [\"7.2\"]\n";
    let (mut background, shutdown) = start_in(&bus, eu_region).await;
    for node in [&mut dev, &mut eu] {
        let sender = node.accept_register().await;
        assert_eq!(sender, (ServiceKind::Dispatch, Scope::Global));
    }
    for node in [&mut dev, &mut eu] {
        node.answer_heartbeat(HeartbeatResult::KNOWN).await;
    }
    shutdown.cancel();
    while let Some(joined) = background.join_next().await {
        joined.unwrap().unwrap();
    }
    for node in [&mut dev, &mut eu] {
        timeout(WAIT, node.unregister.next())
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn a_superseded_heartbeat_unregisters_every_region_then_ends_dispatch() {
    let bus = InProcessBus::new();
    let mut dev = FakeNode::new(&bus, "dev").await;
    let mut eu = FakeNode::new(&bus, "eu").await;
    let eu_region = "[dispatch.regions.eu]\ntitle = \"EU\"\naccept_versions = [\"7.2\"]\n";
    let (mut background, shutdown) = start_in(&bus, eu_region).await;
    dev.accept_register().await;
    eu.accept_register().await;
    dev.answer_heartbeat(HeartbeatResult::SUPERSEDED).await;
    let first = timeout(WAIT, background.join_next()).await.unwrap();
    let first = first.unwrap().unwrap();
    assert!(matches!(first, Err(DispatchError::Superseded(region)) if region == "dev"));
    assert!(!shutdown.is_cancelled());
    // Zero wait: a detached publish after dispatch ended would still pass with time to run.
    timeout(Duration::ZERO, eu.unregister.next())
        .await
        .expect("eu unregistered before dispatch ended")
        .unwrap();
}
