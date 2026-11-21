use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::time::Duration;

use open_shen_admin::{AdminConfig, AdminServerError, AdminTlsConfig, TokenConfig};
use open_shen_admin_api::v1;
use open_shen_admin_api::v1::admin_service_client::AdminServiceClient;
use open_shen_transport::catalogue::{game, node, sdk};
use open_shen_transport::proto::{
    AdminCommandReq, AdminCommandRsp, AppendAuditRsp, AuditEntry, LocatePlayersRsp, PlayerLocation,
    PlayerPresence,
};
use open_shen_transport::{
    Broker, BrokerConfig, Delivery, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use open_shen_types::PermissionSet;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint};
use tonic::{Code, Request, Status};

const OPS: &str = "ops-token-0123456789abcdef0123456789";
const READER: &str = "reader-token-0123456789abcdef0123456";
const UID: u32 = 100_000_001;

fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = match kind.is_global() {
        true => Scope::Global,
        false => Scope::Region(Region::new("dev").unwrap()),
    };
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

fn free_port() -> SocketAddr {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap()
}

fn token(name: &str, secret: &str, permissions: &str) -> TokenConfig {
    TokenConfig {
        name: name.to_owned(),
        token: Some(secret.to_owned()),
        token_env: None,
        permissions: PermissionSet::parse(permissions).unwrap(),
    }
}

fn config(listen: SocketAddr, tls: Option<AdminTlsConfig>) -> AdminConfig {
    AdminConfig {
        listen,
        tls,
        tokens: vec![
            token("ops", OPS, "*"),
            token("reader", READER, "admin.server.list"),
        ],
        ..AdminConfig::default()
    }
}

/// Node places the player on game 2, and game 2 answers every command with one line.
async fn fake_region(bus: &InProcessBus) {
    let node = broker(bus, ServiceKind::Node, 1);
    let mut locates = node
        .serve(&node.route(&node::PLAYER_LOCATE), Delivery::Fanout)
        .await
        .unwrap();
    tokio::spawn(async move {
        while let Some(request) = locates.next().await {
            let located = LocatePlayersRsp {
                players: vec![PlayerLocation {
                    uid: UID,
                    presence: PlayerPresence::ONLINE,
                    game_id: 2,
                    ..PlayerLocation::default()
                }],
                ..LocatePlayersRsp::default()
            };
            request.reply(&located).await.unwrap();
        }
    });

    let game = broker(bus, ServiceKind::Game, 2);
    let route = game.route_to(&game::ADMIN_COMMAND, ServerId::new(2).unwrap());
    let mut commands = game.serve(&route, Delivery::Fanout).await.unwrap();
    tokio::spawn(async move {
        while let Some(request) = commands.next().await {
            let AdminCommandReq { uid, .. } = request.message.clone();
            let reply = AdminCommandRsp {
                output: vec![format!("gave 1000 x 202 to {uid}")],
                ..AdminCommandRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }
    });
}

/// A fake sdk that keeps every audit row it is sent and accepts it.
async fn audit_rows(bus: &InProcessBus) -> UnboundedReceiver<AuditEntry> {
    let sdk = broker(bus, ServiceKind::Sdk, 1);
    let mut appends = sdk
        .serve(&sdk.route(&sdk::AUDIT_APPEND), Delivery::Fanout)
        .await
        .unwrap();
    let (rows, received) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(request) = appends.next().await {
            let _ = rows.send(request.message.entry.clone().unwrap_or_default());
            request.reply(&AppendAuditRsp::default()).await.unwrap();
        }
    });
    received
}

struct Running {
    shutdown: CancellationToken,
    task: JoinHandle<Result<(), AdminServerError>>,
}

impl Running {
    async fn stop(self) {
        self.shutdown.cancel();
        self.task.await.unwrap().unwrap();
    }
}

fn start(bus: &InProcessBus, config: AdminConfig) -> Running {
    let shutdown = CancellationToken::new();
    let admin = broker(bus, ServiceKind::Admin, 1);
    let task = tokio::spawn(open_shen_admin::run(config, admin, shutdown.clone()));
    Running { shutdown, task }
}

/// Retries while the server is still binding.
async fn connect(endpoint: Endpoint) -> Channel {
    for _ in 0..100 {
        if let Ok(channel) = endpoint.connect().await {
            return channel;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the admin server never accepted a connection");
}

fn bearer<T>(secret: &str, message: T) -> Request<T> {
    let mut request = Request::new(message);
    let value = format!("Bearer {secret}").parse().unwrap();
    request.metadata_mut().insert("authorization", value);
    request
}

fn give() -> v1::RunOpRequest {
    v1::RunOpRequest {
        target_uid: UID,
        op: Some(v1::run_op_request::Op::Give(v1::GiveItems {
            items: vec![v1::ItemStack {
                item_id: 202,
                count: 1000,
            }],
        })),
        ..v1::RunOpRequest::default()
    }
}

fn code(result: Result<impl Sized, Status>) -> Code {
    result.err().map_or(Code::Ok, |status| status.code())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_round_trip_from_client_to_fake_game_returns_its_output() {
    let bus = InProcessBus::new();
    fake_region(&bus).await;
    let listen = free_port();
    let running = start(&bus, config(listen, None));
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(connect(endpoint).await);

    let reply = client.run_op(bearer(OPS, give())).await.unwrap();

    assert_eq!(reply.into_inner().output, ["gave 1000 x 202 to 100000001"]);
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_without_the_node_is_denied_and_a_wrong_one_unauthenticated() {
    let bus = InProcessBus::new();
    fake_region(&bus).await;
    let listen = free_port();
    let running = start(&bus, config(listen, None));
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(connect(endpoint).await);

    let denied = client.run_op(bearer(READER, give())).await;
    let wrong = client.run_op(bearer("not-a-token", give())).await;

    let denied = denied.unwrap_err();
    assert_eq!(denied.code(), Code::PermissionDenied);
    assert_eq!(denied.message(), "missing command.give");
    assert_eq!(code(wrong), Code::Unauthenticated);
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frontend_refusal_is_recorded_through_audit() {
    let bus = InProcessBus::new();
    let mut rows = audit_rows(&bus).await;
    let listen = free_port();
    let running = start(&bus, config(listen, None));
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(connect(endpoint).await);

    let denied = client.run_op(bearer(READER, give())).await;

    assert_eq!(code(denied), Code::PermissionDenied);
    let row = rows
        .try_recv()
        .expect("the refusal row lands before the reply");
    assert_eq!(row.caller, "token reader");
    assert_eq!(row.op, "grant_items");
    assert_eq!(row.target_uid, UID);
    assert_eq!(row.outcome, "no permission: command.give");
    assert!(rows.try_recv().is_err(), "one row per refusal");
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_refused_after_the_node_check_is_audited() {
    let bus = InProcessBus::new();
    let mut rows = audit_rows(&bus).await;
    let listen = free_port();
    let running = start(&bus, config(listen, None));
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(connect(endpoint).await);
    let import = v1::ImportPlayerRequest {
        uid: UID,
        export: Some(v1::PlayerExport {
            format: 2,
            uid: UID,
            ..v1::PlayerExport::default()
        }),
        ..v1::ImportPlayerRequest::default()
    };
    let maintenance = v1::SetMaintenanceRequest {
        allow_ips: vec!["not-an-ip".to_owned()],
        ..v1::SetMaintenanceRequest::default()
    };

    let imported = client.import_player(bearer(OPS, import)).await;
    let set = client.set_maintenance(bearer(OPS, maintenance)).await;

    assert_eq!(code(imported), Code::InvalidArgument);
    assert_eq!(code(set), Code::InvalidArgument);
    let import = rows
        .try_recv()
        .expect("the import's row lands before the reply");
    assert_eq!(
        (import.op.as_str(), import.target_uid),
        ("import_player", UID)
    );
    assert_eq!(import.outcome, "export format 2 is not 1");
    let set = rows
        .try_recv()
        .expect("the window's row lands before the reply");
    assert_eq!(
        (set.op.as_str(), set.region.as_str()),
        ("set_maintenance", "dev")
    );
    assert_eq!(set.outcome, "\"not-an-ip\" is not an IP address");
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_round_trip_over_tls_with_the_generated_certificate_as_ca() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("open-shen-admin-service-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let tls = AdminTlsConfig {
        dir: dir.clone(),
        names: vec!["localhost".to_owned()],
    };
    let bus = InProcessBus::new();
    fake_region(&bus).await;
    let listen = free_port();
    let running = start(&bus, config(listen, Some(tls)));

    let mut cert = None;
    for _ in 0..100 {
        cert = std::fs::read(dir.join("cert.pem")).ok();
        if cert.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let ca = Certificate::from_pem(cert.expect("the server wrote its certificate"));
    let tls = ClientTlsConfig::new()
        .ca_certificate(ca)
        .domain_name("localhost");
    let endpoint = Endpoint::from_shared(format!("https://{listen}"))
        .unwrap()
        .tls_config(tls)
        .unwrap();
    let mut client = AdminServiceClient::new(connect(endpoint).await);

    let reply = client.run_op(bearer(OPS, give())).await.unwrap();

    assert_eq!(reply.into_inner().output, ["gave 1000 x 202 to 100000001"]);
    running.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_non_loopback_listen_without_tls_never_serves() {
    let bus = InProcessBus::new();
    let open = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0));

    let ran = start(&bus, config(open, None)).task.await.unwrap();

    assert!(matches!(ran, Err(AdminServerError::Config(_))), "{ran:?}");
}
