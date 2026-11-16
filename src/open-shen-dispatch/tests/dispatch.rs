use std::path::Path;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_bootstrap::ConfigDoc;
use open_shen_dispatch::{DispatchError, load_config, start};
use open_shen_proto::Message;
use open_shen_proto::game::{QueryCurrRegionHttpRsp, QueryRegionListHttpRsp};
use open_shen_transport::catalogue::dispatch::GATE_HEARTBEAT;
use open_shen_transport::proto::{GateHeartbeatNotify, GateState};
use open_shen_transport::{
    Broker, BrokerConfig, Context, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const CUR_REGION: &str = "/query_cur_region/dev?version=OSRELWin7.2.0&key_id=99";

struct Harness {
    router: Router,
    gate: Broker,
    _background: JoinSet<Result<(), DispatchError>>,
    _shutdown: CancellationToken,
}

fn broker_config() -> BrokerConfig {
    toml::from_str("kind = \"in_process\"").unwrap()
}

async fn harness() -> Harness {
    let keys = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys");
    let text = format!(
        "[dispatch]\n[dispatch.http]\nlisten = \"127.0.0.1:0\"\n\
         [dispatch.regions.dev]\ntitle = \"Open Shen\"\naccept_versions = [\"7.2\"]\n\
         [crypto]\nkeys_dir = {:?}\n",
        keys.display().to_string()
    );
    let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
    let bus = InProcessBus::new();
    let id = ServerId::new(1).unwrap();
    let identity = Identity::new(Scope::Global, ServiceKind::Dispatch, id).unwrap();
    let dispatch = Broker::in_process(&bus, identity, &broker_config());
    let dev = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(dev, ServiceKind::Gate, id).unwrap();
    let gate = Broker::in_process(&bus, identity, &broker_config());
    let shutdown = CancellationToken::new();
    let service = start(config, dispatch, shutdown.clone()).await.unwrap();
    Harness {
        router: service.router,
        gate,
        _background: service.background,
        _shutdown: shutdown,
    }
}

async fn beat(gate: &Broker) {
    let beat = GateHeartbeatNotify {
        host: "10.0.0.1".into(),
        port: 22101,
        state: GateState::LIVE,
        interval_ms: 5_000,
        ..GateHeartbeatNotify::default()
    };
    let route = gate.topic(&GATE_HEARTBEAT);
    gate.publish(&route, &beat, &Context::new_trace())
        .await
        .unwrap();
}

async fn get(router: &Router, uri: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::get(uri).header("host", "127.0.0.1:8081");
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
    let (status, body) = get(router, CUR_REGION).await;
    assert_eq!(status, StatusCode::OK);
    let sealed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sealed["sign"], "");
    let content = STANDARD
        .decode(sealed["content"].as_str().unwrap())
        .unwrap();
    QueryCurrRegionHttpRsp::decode(&content).unwrap()
}

/// Lets the heartbeat task run; paused time never advances while a task is runnable.
async fn settle() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_beating_gate_is_served_until_it_stops_beating() {
    let harness = harness().await;
    assert_eq!(cur_region(&harness.router).await.retcode, -1);

    beat(&harness.gate).await;
    settle().await;
    let rsp = cur_region(&harness.router).await;
    assert_eq!(rsp.retcode, 0);
    assert_eq!(rsp.region_info.unwrap().gateserver_ip, "10.0.0.1");

    tokio::time::advance(Duration::from_secs(10)).await;
    beat(&harness.gate).await;
    settle().await;
    tokio::time::advance(Duration::from_secs(14)).await;
    assert_eq!(cur_region(&harness.router).await.retcode, 0);
    tokio::time::advance(Duration::from_secs(2)).await;
    settle().await;
    assert_eq!(cur_region(&harness.router).await.retcode, -1);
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
