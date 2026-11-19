use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::{info, warn};

use super::{AdminError, AdminOutcome, AdminRequest, CallerInfo, admin_op};
use crate::broker::Broker;
use crate::catalogue::{game, node, sdk};
use crate::envelope::Context;
use crate::error::BrokerError;
use crate::identity::ServerId;
use crate::incoming::FailStatus;
use crate::proto::{
    AdminCommandReq, AppendAuditReq, AuditEntry, CommandServersReq, LocatePlayersReq,
    PlayerPresence,
};

/// Sends each admin op to the server that owns it, and writes one audit row per op.
#[derive(Clone)]
pub struct AdminRouter {
    broker: Broker,
}

impl AdminRouter {
    pub fn new(broker: Broker) -> Self {
        Self { broker }
    }

    pub async fn run(&self, request: AdminRequest) -> Result<AdminOutcome, AdminError> {
        let routed = self.route(&request).await;
        let entry = AuditEntry {
            at_ms: UnixMillis::now().0,
            caller: request.caller.to_string(),
            op: op_name(request.op.op.as_ref()).to_owned(),
            region: self.broker.scope().as_str().to_owned(),
            target_uid: request.target.map_or(0, |uid| uid.0),
            outcome: outcome(&routed),
            ..AuditEntry::default()
        };
        self.audit(entry).await;

        routed.map(|lines| AdminOutcome { lines })
    }

    /// One row in sdk's audit table; a failed append only logs, the op's answer stands.
    pub async fn audit(&self, entry: AuditEntry) {
        info!(
            target: "audit",
            "{} ran {} on {}: {}", entry.caller, entry.op, entry.target_uid, entry.outcome
        );
        let route = self.broker.route(&sdk::AUDIT_APPEND);
        let request = AppendAuditReq {
            entry: Some(entry),
            ..AppendAuditReq::default()
        };
        match self
            .broker
            .request(&route, &request, &Context::new_trace())
            .await
        {
            Ok(rsp) if Retcode(rsp.retcode).is_success() => {}
            Ok(rsp) => warn!("audit row refused with {}: {request:?}", rsp.retcode),
            Err(error) => warn!("audit row not written, {error}: {request:?}"),
        }
    }

    /// Every built op runs on the target's game; a move between locate and call locates again.
    async fn route(&self, request: &AdminRequest) -> Result<Vec<String>, AdminError> {
        let Some(op) = &request.op.op else {
            return Err(AdminError::BadArgument("the op is unset".to_owned()));
        };
        let Some(uid) = request.target else {
            return Err(AdminError::BadArgument(
                "the op needs a target player".to_owned(),
            ));
        };
        for _ in 0..LOCATE_ATTEMPTS {
            let game = self
                .locate(uid)
                .await?
                .ok_or(AdminError::PlayerOffline(uid))?;
            if let admin_op::Op::Custom(custom) = op {
                self.require_registered(&custom.name, game).await?;
            }
            match self.send(game, uid, request).await {
                Err(AdminError::NotHere) => continue,
                sent => return sent,
            }
        }
        Err(AdminError::PlayerOffline(uid))
    }

    /// The game holding `uid` online; save-wait and unknown count as offline.
    async fn locate(&self, uid: Uid) -> Result<Option<ServerId>, AdminError> {
        let route = self.broker.route(&node::PLAYER_LOCATE);
        let request = LocatePlayersReq {
            uids: vec![uid.0],
            ..LocatePlayersReq::default()
        };
        let context = Context::new_trace();
        let rsp = self.broker.request(&route, &request, &context).await;
        let rsp = rsp.map_err(|error| broker_error("node", error))?;
        let online = rsp
            .players
            .iter()
            .find(|player| player.uid == uid.0 && player.presence == PlayerPresence::ONLINE);

        Ok(online.and_then(|player| ServerId::new(player.game_id)))
    }

    /// Names only: another game's alias may be this name, and that game would not run it.
    async fn require_registered(&self, name: &str, game: ServerId) -> Result<(), AdminError> {
        let route = self.broker.route(&node::COMMAND_SERVERS);
        let request = CommandServersReq {
            name: name.to_owned(),
            names_only: true,
            ..CommandServersReq::default()
        };
        let context = Context::new_trace();
        let rsp = self.broker.request(&route, &request, &context).await;
        let rsp = rsp.map_err(|error| broker_error("node", error))?;
        if rsp.server_ids.contains(&game.get()) {
            return Ok(());
        }

        let game = game.get();
        Err(AdminError::UnknownCommand(format!(
            "{name} is not registered on game {game}"
        )))
    }

    async fn send(
        &self,
        game: ServerId,
        uid: Uid,
        request: &AdminRequest,
    ) -> Result<Vec<String>, AdminError> {
        let route = self.broker.route_to(&game::ADMIN_COMMAND, game);
        let command = AdminCommandReq {
            uid: uid.0,
            caller: Some(CallerInfo::from(&request.caller)),
            op: Some(request.op.clone()),
            ..AdminCommandReq::default()
        };
        let context = Context::new_trace();
        let rsp = self.broker.request(&route, &command, &context).await;
        let rsp = rsp.map_err(|error| broker_error("game", error))?;

        AdminError::from_command_rsp(uid, rsp)
    }
}

/// The first locate and one more after a `NotHere`.
const LOCATE_ATTEMPTS: usize = 2;

fn op_name(op: Option<&admin_op::Op>) -> &'static str {
    match op {
        Some(admin_op::Op::GrantItems(_)) => "grant_items",
        Some(admin_op::Op::Teleport(_)) => "teleport",
        Some(admin_op::Op::Spawn(_)) => "spawn",
        Some(admin_op::Op::SetProp(_)) => "set_prop",
        Some(admin_op::Op::Custom(_)) => "custom",
        Some(admin_op::Op::Godmode(_)) => "godmode",
        None => "none",
    }
}

fn outcome(routed: &Result<Vec<String>, AdminError>) -> String {
    match routed {
        Ok(_) => "ok".to_owned(),
        Err(error) => error.to_string(),
    }
}

fn broker_error(service: &'static str, error: BrokerError) -> AdminError {
    match error {
        BrokerError::NoResponders { .. } | BrokerError::Closed => AdminError::Unavailable(service),
        BrokerError::Timeout { .. } => AdminError::Timeout(service),
        BrokerError::Remote {
            status: FailStatus::BadRequest,
            error,
            ..
        } => AdminError::BadArgument(error),
        other => AdminError::Internal(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ItemCount, ItemId};
    use tokio::task::JoinHandle;

    use super::*;
    use crate::admin::{Caller, CustomOp, GrantItemsOp, TeleportOp};
    use crate::config::BrokerConfig;
    use crate::identity::{Identity, Region, Scope, ServiceKind};
    use crate::in_process::InProcessBus;
    use crate::incoming::Service;
    use crate::proto::{
        AdminCommandRsp, AdminErrorCode, AdminOp, AppendAuditRsp, CommandServersRsp,
        LocatePlayersRsp, PlayerLocation,
    };
    use crate::subject::{Delivery, QueueGroup};

    const UID: Uid = Uid(100_000_001);

    fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(Region::new("dev").unwrap()),
        };
        let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    fn queue(kind: ServiceKind) -> Delivery {
        Delivery::Queue(QueueGroup::service(kind))
    }

    fn console() -> Caller {
        Caller::Console {
            server: ServerId::new(1).unwrap(),
        }
    }

    fn request(op: admin_op::Op) -> AdminRequest {
        AdminRequest {
            caller: console(),
            target: Some(UID),
            op: AdminOp {
                op: Some(op),
                ..AdminOp::default()
            },
        }
    }

    fn give() -> AdminRequest {
        request(admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![
                ItemCount {
                    item: ItemId(202),
                    count: 1000,
                }
                .into(),
            ],
            ..GrantItemsOp::default()
        }))
    }

    fn custom(name: &str) -> AdminRequest {
        request(admin_op::Op::Custom(CustomOp {
            name: name.to_owned(),
            args: vec!["30".to_owned()],
            ..CustomOp::default()
        }))
    }

    fn located(presence: PlayerPresence, game_id: u32) -> LocatePlayersRsp {
        LocatePlayersRsp {
            players: vec![PlayerLocation {
                uid: UID.0,
                presence,
                game_id,
                ..PlayerLocation::default()
            }],
            ..LocatePlayersRsp::default()
        }
    }

    /// Answers every locate with the next reply of `replies`, the last one repeating.
    async fn node(bus: &InProcessBus, replies: Vec<LocatePlayersRsp>) -> JoinHandle<()> {
        let node = broker(bus, ServiceKind::Node, 1);
        let route = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&route, queue(ServiceKind::Node)).await.unwrap();
        tokio::spawn(async move {
            let mut at = 0;
            while let Some(request) = locates.next().await {
                let reply = replies[at.min(replies.len() - 1)].clone();
                at += 1;
                request.reply(&reply).await.unwrap();
            }
        })
    }

    /// Answers `command.servers` with `servers`, and keeps each request it saw.
    async fn command_servers(
        bus: &InProcessBus,
        servers: Vec<u32>,
    ) -> (
        JoinHandle<()>,
        tokio::sync::mpsc::UnboundedReceiver<CommandServersReq>,
    ) {
        let node = broker(bus, ServiceKind::Node, 1);
        let route = node.route(&node::COMMAND_SERVERS);
        let mut asks = node.serve(&route, queue(ServiceKind::Node)).await.unwrap();
        let (seen, received) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            while let Some(request) = asks.next().await {
                seen.send(request.message.clone()).unwrap();
                let reply = CommandServersRsp {
                    server_ids: servers.clone(),
                    ..CommandServersRsp::default()
                };
                request.reply(&reply).await.unwrap();
            }
        });
        (task, received)
    }

    async fn game(bus: &InProcessBus, id: u32) -> Service<AdminCommandReq, AdminCommandRsp> {
        let game = broker(bus, ServiceKind::Game, id);
        let route = game.route_to(&game::ADMIN_COMMAND, ServerId::new(id).unwrap());
        game.serve(&route, Delivery::Fanout).await.unwrap()
    }

    async fn audits(bus: &InProcessBus) -> Service<AppendAuditReq, AppendAuditRsp> {
        let sdk = broker(bus, ServiceKind::Sdk, 1);
        let route = sdk.route(&sdk::AUDIT_APPEND);
        sdk.serve(&route, queue(ServiceKind::Sdk)).await.unwrap()
    }

    fn router(bus: &InProcessBus) -> AdminRouter {
        AdminRouter::new(broker(bus, ServiceKind::Game, 9))
    }

    fn output(line: &str) -> AdminCommandRsp {
        AdminCommandRsp {
            output: vec![line.to_owned()],
            ..AdminCommandRsp::default()
        }
    }

    fn not_here() -> AdminCommandRsp {
        AdminError::NotHere.to_command_rsp()
    }

    /// Answers the next command on `game` with `reply` and returns what it was asked.
    async fn answer(
        game: &mut Service<AdminCommandReq, AdminCommandRsp>,
        reply: AdminCommandRsp,
    ) -> AdminCommandReq {
        let request = game.next().await.unwrap();
        let asked = request.message.clone();
        request.reply(&reply).await.unwrap();
        asked
    }

    #[tokio::test]
    async fn an_online_grant_goes_to_the_game_holding_the_player() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(give()).await });
        let asked = answer(&mut game, output("gave 1000 x 202 to 100000001")).await;

        assert_eq!(asked.uid, UID.0);
        assert_eq!(
            Caller::try_from(asked.caller.as_ref().unwrap()),
            Ok(console())
        );
        assert!(matches!(
            asked.op.unwrap().op,
            Some(admin_op::Op::GrantItems(_))
        ));
        let lines = run.await.unwrap().unwrap().lines;
        assert_eq!(lines, ["gave 1000 x 202 to 100000001"]);
    }

    #[tokio::test]
    async fn an_offline_or_save_wait_player_is_player_offline() {
        for presence in [PlayerPresence::OFFLINE, PlayerPresence::SAVE_WAIT] {
            let bus = InProcessBus::new();
            let _node = node(&bus, vec![located(presence, 2)]).await;
            let _audits = audits(&bus).await;
            let teleport = request(admin_op::Op::Teleport(TeleportOp::default()));

            let ran = router(&bus).run(teleport).await;

            assert_eq!(ran, Err(AdminError::PlayerOffline(UID)), "{presence:?}");
        }
    }

    #[tokio::test]
    async fn an_unknown_uid_is_player_offline() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = audits(&bus).await;

        let ran = router(&bus).run(give()).await;

        assert_eq!(ran, Err(AdminError::PlayerOffline(UID)));
    }

    #[tokio::test]
    async fn not_here_locates_again_once() {
        let bus = InProcessBus::new();
        let replies = vec![
            located(PlayerPresence::ONLINE, 2),
            located(PlayerPresence::ONLINE, 3),
        ];
        let _node = node(&bus, replies).await;
        let (mut first, mut second) = (game(&bus, 2).await, game(&bus, 3).await);
        let _audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(give()).await });
        answer(&mut first, not_here()).await;
        answer(&mut second, output("gave")).await;

        assert_eq!(run.await.unwrap().unwrap().lines, ["gave"]);
    }

    #[tokio::test]
    async fn a_second_not_here_is_player_offline() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(give()).await });
        answer(&mut game, not_here()).await;
        answer(&mut game, not_here()).await;

        assert_eq!(run.await.unwrap(), Err(AdminError::PlayerOffline(UID)));
    }

    #[tokio::test]
    async fn a_rejected_op_carries_the_games_retcode() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(give()).await });
        let rejected = AdminError::Rejected(Retcode::SVR_ERROR);
        answer(&mut game, rejected.to_command_rsp()).await;

        assert_eq!(run.await.unwrap(), Err(rejected));
    }

    #[tokio::test]
    async fn a_custom_op_goes_only_to_a_game_that_registered_its_name() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let (_servers, mut asked) = command_servers(&bus, vec![1, 2]).await;
        let mut game = game(&bus, 2).await;
        let _audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(custom("rain")).await });
        let sent = answer(&mut game, output("raining")).await;

        let ask = asked.recv().await.unwrap();
        assert_eq!(ask.name, "rain");
        assert!(ask.names_only);
        let Some(admin_op::Op::Custom(op)) = sent.op.unwrap().op else {
            panic!("the game got another op");
        };
        assert_eq!(
            (op.name.as_str(), op.args.as_slice()),
            ("rain", &["30".to_owned()][..])
        );
        assert_eq!(run.await.unwrap().unwrap().lines, ["raining"]);
    }

    #[tokio::test]
    async fn a_custom_op_for_a_game_without_the_command_is_unknown_command_naming_the_game() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let (_servers, _asked) = command_servers(&bus, vec![1, 3]).await;
        let _audits = audits(&bus).await;

        let ran = router(&bus).run(custom("rain")).await;

        let unknown = AdminError::UnknownCommand("rain is not registered on game 2".to_owned());
        assert_eq!(ran, Err(unknown));
    }

    #[tokio::test]
    async fn an_op_without_a_target_or_a_variant_is_a_bad_argument() {
        let bus = InProcessBus::new();
        let _audits = audits(&bus).await;
        let untargeted = AdminRequest {
            target: None,
            ..give()
        };
        let empty = AdminRequest {
            op: AdminOp::default(),
            ..give()
        };

        for request in [untargeted, empty] {
            let ran = router(&bus).run(request).await;
            assert!(matches!(ran, Err(AdminError::BadArgument(_))), "{ran:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn no_responders_is_unavailable() {
        let bus = InProcessBus::new();
        let _audits = audits(&bus).await;

        let ran = router(&bus).run(give()).await;

        assert_eq!(ran, Err(AdminError::Unavailable("node")));
    }

    #[tokio::test]
    async fn every_op_appends_one_audit_row_with_its_outcome() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let mut audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(give()).await });
        let append = audits.next().await.unwrap();
        let entry = append.message.entry.clone().unwrap();
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        assert!(run.await.unwrap().is_err());
        assert_eq!(entry.caller, "console 1");
        assert_eq!(entry.op, "grant_items");
        assert_eq!(entry.region, "dev");
        assert_eq!(entry.target_uid, UID.0);
        assert_eq!(entry.outcome, "player 100000001 is offline");
        assert!(entry.at_ms > 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_audit_append_failure_does_not_fail_the_op() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(give()).await });
        answer(&mut game, output("gave")).await;

        assert_eq!(run.await.unwrap().unwrap().lines, ["gave"]);
    }

    #[test]
    fn a_failed_game_reply_without_a_code_is_internal() {
        let rsp = AdminCommandRsp {
            retcode: Retcode::FAIL.0,
            error: AdminErrorCode::NONE,
            message: "world gone".to_owned(),
            ..AdminCommandRsp::default()
        };
        assert_eq!(
            AdminError::from_command_rsp(UID, rsp),
            Err(AdminError::Internal("world gone".to_owned()))
        );
    }
}
