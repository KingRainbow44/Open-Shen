use std::net::SocketAddr;
use std::time::Duration;

use open_shen_bootstrap::ConfigDoc;
use open_shen_sdk::{SdkConfig, SdkError, load_config, run, start};
use open_shen_transport::catalogue::{node, sdk};
use open_shen_transport::proto::{
    HeartbeatResult, RegisterServerReq, RegisterServerRsp, ServerHeartbeatRsp,
    UnregisterServerNotify, VerifyTokenReq,
};
use open_shen_transport::{
    Broker, BrokerConfig, Context, Delivery, Identity, InProcessBus, QueueGroup, Region, Scope,
    ServerId, Service, ServiceKind, Subscription,
};
use open_shen_types::Retcode;
use tokio::net::TcpListener;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

const WAIT: Duration = Duration::from_secs(5);

fn config(sdk: &str, listen: SocketAddr) -> SdkConfig {
    config_with_broker(sdk, listen, "")
}

fn config_with_broker(sdk: &str, listen: SocketAddr, broker: &str) -> SdkConfig {
    let text = format!(
        "[sdk]\npassword_transport = \"rsa_or_plain\"\n{sdk}\n\
         [sdk.http]\nlisten = \"{listen}\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
         [broker]\nkind = \"in_process\"\n{broker}\n"
    );
    load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap()
}

fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
    let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

struct FakeNode {
    register: Service<RegisterServerReq, RegisterServerRsp>,
    unregister: Subscription<UnregisterServerNotify>,
    broker: Broker,
}

impl FakeNode {
    async fn new(bus: &InProcessBus, region: &str) -> Self {
        let scope = Scope::Region(Region::new(region).unwrap());
        let broker = broker(bus, scope, ServiceKind::Node);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let register = broker.route(&node::SERVER_REGISTER);
        let unregister = broker.topic(&node::SERVER_UNREGISTER);
        Self {
            register: broker.serve(&register, group()).await.unwrap(),
            unregister: broker.subscribe(&unregister, group()).await.unwrap(),
            broker,
        }
    }

    /// The registering server's kind and scope.
    async fn accept_register(&mut self) -> (ServiceKind, Scope) {
        let request = timeout(WAIT, self.register.next()).await.unwrap().unwrap();
        let sender = (request.sender.kind, request.sender.scope.clone());
        let reply = RegisterServerRsp {
            retcode: Retcode::SUCC.0,
            node_incarnation: 7,
            ..RegisterServerRsp::default()
        };
        request.reply(&reply).await.unwrap();
        sender
    }
}

async fn status(address: SocketAddr, path: &str) -> u16 {
    let url = format!("http://{address}{path}");
    reqwest::get(url).await.unwrap().status().as_u16()
}

async fn free_address() -> SocketAddr {
    let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
    probe.local_addr().unwrap()
}

#[tokio::test]
async fn sdk_registers_with_the_node_of_each_configured_region() {
    let bus = InProcessBus::new();
    let mut dev = FakeNode::new(&bus, "dev").await;
    let mut eu = FakeNode::new(&bus, "eu").await;
    let sdk = broker(&bus, Scope::Global, ServiceKind::Sdk);
    let shutdown = CancellationToken::new();
    let config = config(r#"regions = ["dev", "eu"]"#, free_address().await);
    let mut service = start(config, sdk, shutdown.clone()).await.unwrap();

    assert_eq!(
        dev.accept_register().await,
        (ServiceKind::Sdk, Scope::Global)
    );
    assert_eq!(
        eu.accept_register().await,
        (ServiceKind::Sdk, Scope::Global)
    );
    shutdown.cancel();
    while let Some(joined) = service.background.join_next().await {
        joined.unwrap().unwrap();
    }
    for node in [&mut dev, &mut eu] {
        timeout(WAIT, node.unregister.next())
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn start_leaves_healthz_out_and_run_serves_it() {
    let bus = InProcessBus::new();
    let shutdown = CancellationToken::new();
    let service = start(
        config("", free_address().await),
        broker(&bus, Scope::Global, ServiceKind::Sdk),
        shutdown.clone(),
    )
    .await
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let started = listener.local_addr().unwrap();
    let router = service
        .router
        .into_make_service_with_connect_info::<SocketAddr>();
    let serving = tokio::spawn(async move { axum::serve(listener, router).await });
    assert_eq!(status(started, "/healthz").await, 404);
    serving.abort();

    let listen = free_address().await;
    let sdk = broker(&bus, Scope::Global, ServiceKind::Sdk);
    let running = tokio::spawn(run(config("", listen), sdk, shutdown.clone()));
    let healthz = timeout(WAIT, async {
        loop {
            match reqwest::get(format!("http://{listen}/healthz")).await {
                Ok(response) => break response.status().as_u16(),
                Err(_) => tokio::task::yield_now().await,
            }
        }
    });
    assert_eq!(healthz.await.unwrap(), 200);
    let wrong_method = reqwest::Client::new().post(format!("http://{listen}/healthz"));
    let wrong_method = wrong_method.send().await.unwrap().status().as_u16();
    assert_eq!(wrong_method, 404);
    shutdown.cancel();
    running.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_superseded_sdk_ends_once_its_listeners_have_stopped_and_leaves_shutdown_alone() {
    let bus = InProcessBus::new();
    let mut dev = FakeNode::new(&bus, "dev").await;
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let route = dev.broker.route(&node::SERVER_HEARTBEAT);
    let mut heartbeat = dev.broker.serve(&route, group).await.unwrap();

    let shutdown = CancellationToken::new();
    let address = free_address().await;
    let config = config_with_broker(
        r#"regions = ["dev"]"#,
        address,
        "heartbeat_interval_ms = 20",
    );
    let sdk = broker(&bus, Scope::Global, ServiceKind::Sdk);
    let mut service = start(config, sdk, shutdown.clone()).await.unwrap();

    dev.accept_register().await;
    let request = timeout(WAIT, heartbeat.next()).await.unwrap().unwrap();

    let superseded = ServerHeartbeatRsp {
        retcode: Retcode::SUCC.0,
        result: HeartbeatResult::SUPERSEDED,
        ..ServerHeartbeatRsp::default()
    };
    request.reply(&superseded).await.unwrap();

    let first = timeout(WAIT, service.background.join_next()).await.unwrap();
    let first = first.unwrap().unwrap();
    assert!(matches!(first, Err(SdkError::Superseded(region)) if region == "dev"));
    assert!(!shutdown.is_cancelled());

    let region = Scope::Region(Region::new("dev").unwrap());
    let gate = broker(&bus, region, ServiceKind::Gate);
    let route = gate.route(&sdk::TOKEN_VERIFY);
    let verify = VerifyTokenReq::default();

    let asked = timeout(WAIT, gate.request(&route, &verify, &Context::default())).await;
    assert!(asked.unwrap().is_err(), "a listener still answered");
}

#[tokio::test]
async fn run_serves_the_account_api_only_with_a_frontend_section() {
    let bus = InProcessBus::new();
    let shutdown = CancellationToken::new();
    let without = free_address().await;
    let sdk = broker(&bus, Scope::Global, ServiceKind::Sdk);
    let plain = tokio::spawn(run(config("", without), sdk, shutdown.clone()));

    let with = free_address().await;
    let sdk = broker(&bus, Scope::Global, ServiceKind::Sdk);
    let frontend = config("[sdk.frontend]\ncors_origins = []", with);
    let api = tokio::spawn(run(frontend, sdk, shutdown.clone()));

    let spec = |address: SocketAddr| async move {
        let url = format!("http://{address}/api/v1/openapi.json");
        loop {
            match reqwest::get(&url).await {
                Ok(response) => break response.status().as_u16(),
                Err(_) => tokio::task::yield_now().await,
            }
        }
    };
    assert_eq!(timeout(WAIT, spec(with)).await.unwrap(), 200);
    assert_eq!(timeout(WAIT, spec(without)).await.unwrap(), 404);

    let wrong_method = reqwest::Client::new().get(format!("http://{with}/api/v1/login"));
    let wrong_method = wrong_method.send().await.unwrap().status().as_u16();
    assert_eq!(wrong_method, 405);
    shutdown.cancel();
    plain.await.unwrap().unwrap();
    api.await.unwrap().unwrap();
}
