use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use open_shen_admin::{AdminConfig, AdminServerError, AdminTlsConfig, TokenConfig};
use open_shen_admin_api::v1;
use open_shen_admin_api::v1::admin_service_client::AdminServiceClient;
use open_shen_commands::{ArgType, CommandRegistry, LookupKey, TargetRule, arg, command, player};
use open_shen_transport::catalogue::{game, node, sdk};
use open_shen_transport::proto::{
    AdminCommandReq, AdminCommandRsp, AppendAuditRsp, AuditEntry, CallerInfo, CommandInfo,
    ListCommandsRsp, LocatePlayersRsp, PlayerLocation, PlayerPresence, RegisteredCommand,
};
use open_shen_transport::{
    Broker, BrokerConfig, Delivery, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use open_shen_types::PermissionSet;
use tokio::net::TcpListener;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tonic::transport::{Certificate, ClientTlsConfig, Endpoint};
use tonic::{Code, Request, Status};

const OPS: &str = "ops-token-0123456789abcdef0123456789";
const READER: &str = "reader-token-0123456789abcdef0123456";
const GIVER: &str = "giver-token-0123456789abcdef01234567";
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
            token(
                "giver",
                GIVER,
                "command.give,command.give.others,-command.tp",
            ),
        ],
        ..AdminConfig::default()
    }
}

/// Node places the player on game 2, and game 2 answers every command with one line.
///
/// Hands out who sent each command.
async fn fake_region(bus: &InProcessBus) -> UnboundedReceiver<CallerInfo> {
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
    let (callers, received) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(request) = commands.next().await {
            let AdminCommandReq { uid, caller, .. } = request.message.clone();
            let _ = callers.send(caller.unwrap_or_default());
            let reply = AdminCommandRsp {
                output: vec![format!("gave 1000 x 202 to {uid}")],
                ..AdminCommandRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }
    });
    received
}

/// Node lists `give <player> <item> [count]` with its tree.
async fn command_table(bus: &InProcessBus) {
    let give = command("give", "command.give")
        .target(TargetRule::Player)
        .then(
            player().then(
                arg("item", ArgType::lookup(LookupKey::Item))
                    .optional(arg("count", ArgType::int(1, 1_000_000)))
                    .runs(()),
            ),
        );
    let registry = CommandRegistry::new(vec![give]).unwrap();
    let info = CommandInfo::default().with_tree(&registry.commands()[0].flatten());

    let node = broker(bus, ServiceKind::Node, 1);
    let mut lists = node
        .serve(&node.route(&node::COMMANDS_LIST), Delivery::Fanout)
        .await
        .unwrap();
    tokio::spawn(async move {
        while let Some(request) = lists.next().await {
            let row = RegisteredCommand {
                info: Some(info.clone()),
                server_ids: vec![2],
                ..RegisteredCommand::default()
            };
            let listed = ListCommandsRsp { commands: vec![row], ..ListCommandsRsp::default() };
            request.reply(&listed).await.unwrap();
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

/// The test holds the port from bind to serve, so no other test's server can take it.
async fn start(bus: &InProcessBus, tls: Option<AdminTlsConfig>) -> (Running, SocketAddr) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let listen = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let admin = broker(bus, ServiceKind::Admin, 1);

    let serving = open_shen_admin::run_on(listener, config(listen, tls), admin, shutdown.clone());
    let task = tokio::spawn(serving);

    (Running { shutdown, task }, listen)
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
            items: vec![v1::ItemStack { item_id: 202, count: 1000 }],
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
    let (running, listen) = start(&bus, None).await;
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());

    let reply = client.run_op(bearer(OPS, give())).await.unwrap();

    assert_eq!(reply.into_inner().output, ["gave 1000 x 202 to 100000001"]);
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_op_carries_the_tokens_grants_for_the_game_to_check_again() {
    let bus = InProcessBus::new();
    let mut callers = fake_region(&bus).await;
    let (running, listen) = start(&bus, None).await;
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());

    client.run_op(bearer(GIVER, give())).await.unwrap();

    let caller = callers.recv().await.unwrap();
    let grants = "-command.tp,command.give,command.give.others";
    assert_eq!(caller.grants.as_deref(), Some(grants));
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_without_the_node_is_denied_and_a_wrong_one_unauthenticated() {
    let bus = InProcessBus::new();
    fake_region(&bus).await;
    let (running, listen) = start(&bus, None).await;
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());

    let denied = client.run_op(bearer(READER, give())).await;
    let wrong = client.run_op(bearer("not-a-token", give())).await;

    let denied = denied.unwrap_err();
    assert_eq!(denied.code(), Code::PermissionDenied);
    assert_eq!(
        denied.message(),
        "You do not have the permission command.give, which this request needs."
    );
    assert_eq!(code(wrong), Code::Unauthenticated);
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frontend_refusal_is_recorded_through_audit() {
    let bus = InProcessBus::new();
    let mut rows = audit_rows(&bus).await;
    let (running, listen) = start(&bus, None).await;
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());

    let denied = client.run_op(bearer(READER, give())).await;

    assert_eq!(code(denied), Code::PermissionDenied);
    let row = rows
        .try_recv()
        .expect("the refusal row lands before the reply");
    assert_eq!(row.caller, "token reader");
    assert_eq!(row.op, "grant_items");
    assert_eq!(row.target_uid, UID);
    assert_eq!(
        row.outcome,
        "You do not have the permission command.give, which this request needs."
    );
    assert!(rows.try_recv().is_err(), "one row per refusal");
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_refused_after_the_node_check_is_audited() {
    let bus = InProcessBus::new();
    let mut rows = audit_rows(&bus).await;
    let (running, listen) = start(&bus, None).await;
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());
    let import = v1::ImportPlayerRequest {
        uid: UID,
        export: Some(v1::PlayerExport { format: 2, uid: UID, ..v1::PlayerExport::default() }),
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
    assert_eq!(
        import.outcome,
        "The export is in format 2, but this server reads format 1. Export the player again \
         from a server that writes format 1."
    );
    let set = rows
        .try_recv()
        .expect("the window's row lands before the reply");
    assert_eq!(
        (set.op.as_str(), set.region.as_str()),
        ("set_maintenance", "dev")
    );
    assert_eq!(
        set.outcome,
        "\"not-an-ip\" is not an IP address. Write an IPv4 or IPv6 address, such as 203.0.113.7."
    );
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_line_that_cannot_parse_is_refused_and_audited_before_it_is_routed() {
    let bus = InProcessBus::new();
    command_table(&bus).await;
    let mut rows = audit_rows(&bus).await;
    let (running, listen) = start(&bus, None).await;
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());
    let run = v1::RunCommandRequest {
        target_uid: UID,
        line: "give @100000002 mora ten".to_owned(),
        ..v1::RunCommandRequest::default()
    };

    let refused = client.run_command(bearer(OPS, run)).await.unwrap_err();

    assert_eq!(refused.code(), Code::InvalidArgument);
    assert!(refused.message().contains("ten"), "{}", refused.message());
    let row = rows
        .try_recv()
        .expect("the refusal row lands before the reply");
    assert_eq!(
        (row.op.as_str(), row.line.as_str()),
        ("run give", "give @100000002 mora ten")
    );
    assert_eq!((row.caller.as_str(), row.target_uid), ("token ops", UID));
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_command_list_holds_what_the_token_may_run() {
    let bus = InProcessBus::new();
    command_table(&bus).await;
    let (running, listen) = start(&bus, None).await;
    let endpoint = Endpoint::from_shared(format!("http://{listen}")).unwrap();
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());

    let listed = client
        .list_commands(bearer(OPS, v1::ListCommandsRequest::default()))
        .await
        .unwrap();

    let commands = listed.into_inner().commands;
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].usage, ["give <player> <item> [count]"]);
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
    let (running, listen) = start(&bus, Some(tls)).await;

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
    let mut client = AdminServiceClient::new(endpoint.connect().await.unwrap());

    let reply = client.run_op(bearer(OPS, give())).await.unwrap();

    assert_eq!(reply.into_inner().output, ["gave 1000 x 202 to 100000001"]);
    running.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_non_loopback_listen_without_tls_never_serves() {
    let bus = InProcessBus::new();
    let open = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0));

    let admin = broker(&bus, ServiceKind::Admin, 1);
    let ran = open_shen_admin::run(config(open, None), admin, CancellationToken::new()).await;

    assert!(matches!(ran, Err(AdminServerError::Config(_))), "{ran:?}");
}
