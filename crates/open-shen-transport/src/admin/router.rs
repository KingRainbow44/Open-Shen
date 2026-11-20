use open_shen_common::proto::{MailAttachment, MailBody, MailText, mail_body};
use open_shen_proto::game::ActionReasonType;
use open_shen_protobuf::Message;
use open_shen_types::{CloseReason, PermissionSet, Retcode, Uid, UnixMillis};
use tracing::{info, warn};

use super::{
    AdminError, AdminOutcome, AdminRequest, AnnounceOp, Caller, CallerInfo, GrantItemsOp,
    SendMailOp, admin_op, check_grant,
};
use crate::broker::Broker;
use crate::catalogue::{dbgate, game, multi, node, sdk};
use crate::envelope::Context;
use crate::error::BrokerError;
use crate::identity::{Region, Scope, ServerId, ServiceKind};
use crate::incoming::FailStatus;
use crate::multi::{Partition, PartitionMap};
use crate::proto::{
    AccountInfo, AddOfflineOpReq, AdminCommandReq, AppendAuditReq, AuditEntry, CommandServersReq,
    CreateAccountReq, FindPlayerReq, GetAccountReq, GrantItems, KickOutcome, KickPlayerReq,
    ListServersReq, LocatePlayersReq, OfflineOp, OnlineCountReq, PlayerLocation, PlayerPresence,
    PlayerRowSummary, RunCommandReq, SendMailReq, ServerAnnounce, ServerInfo, SetPermissionsReq,
    find_player_req, get_account_req, offline_op,
};
use crate::typed::Route;

/// Sends each admin op to the server that owns it, and writes one audit row per call.
#[derive(Clone)]
pub struct AdminRouter {
    broker: Broker,
}

impl AdminRouter {
    pub fn new(broker: Broker) -> Self {
        Self { broker }
    }

    pub async fn run(&self, request: AdminRequest) -> Result<AdminOutcome, AdminError> {
        let scope = self.scope(request.region.as_ref());
        let routed = self.route(&scope, &request).await;
        let op = op_name(request.op.op.as_ref());
        let routed = self
            .finish(&request.caller, op, &scope, request.target, routed)
            .await;

        routed.map(|lines| AdminOutcome { lines })
    }

    /// A raw line for a game that registered its first word; the game checks the permissions.
    pub async fn run_command(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: RunCommandReq,
    ) -> Result<AdminOutcome, AdminError> {
        let scope = self.scope(region.as_ref());
        let name = request.line.split_whitespace().next().unwrap_or_default();
        let op = format!("run {name}");
        let target = (request.target_uid != 0).then_some(Uid(request.target_uid));

        let ran = self.run_line(caller, &scope, request).await;
        let ran = self.finish(caller, &op, &scope, target, ran).await;

        ran.map(|lines| AdminOutcome { lines })
    }

    /// `held` is the caller's own set; a set given at creation passes the grant guard.
    pub async fn create_account(
        &self,
        caller: &Caller,
        held: &PermissionSet,
        request: CreateAccountReq,
    ) -> Result<AccountInfo, AdminError> {
        let op = format!("create_account {}", request.username);
        let created = self.create(held, &request).await;
        let scope = self.broker.scope().clone();

        self.finish(caller, &op, &scope, None, created).await
    }

    /// `held` must cover both the new set and the account's current one.
    pub async fn set_permissions(
        &self,
        caller: &Caller,
        held: &PermissionSet,
        request: SetPermissionsReq,
    ) -> Result<AccountInfo, AdminError> {
        let op = format!("set_permissions {}", request.account_id);
        let changed = self.write_permissions(held, &request).await;
        let scope = self.broker.scope().clone();

        self.finish(caller, &op, &scope, None, changed).await
    }

    pub async fn get_account(
        &self,
        caller: &Caller,
        request: GetAccountReq,
    ) -> Result<AccountInfo, AdminError> {
        let op = format!("get_account {}", account_key(&request).unwrap_or_default());
        let found = self.read_account(&request).await;
        let scope = self.broker.scope().clone();

        self.finish(caller, &op, &scope, None, found).await
    }

    pub async fn find_players(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: FindPlayerReq,
    ) -> Result<Vec<PlayerRowSummary>, AdminError> {
        let scope = self.scope(region.as_ref());
        let target = match request.by {
            Some(find_player_req::By::Uid(uid)) => Some(Uid(uid)),
            _ => None,
        };

        let found = self.find(&scope, &request).await;

        self.finish(caller, "find_players", &scope, target, found)
            .await
    }

    /// Unknown uids are left out of the answer.
    pub async fn player_status(
        &self,
        caller: &Caller,
        region: Option<Region>,
        uids: Vec<Uid>,
    ) -> Result<Vec<PlayerLocation>, AdminError> {
        let scope = self.scope(region.as_ref());
        let target = match uids[..] {
            [uid] => Some(uid),
            _ => None,
        };

        let located = match uids.is_empty() {
            true => Err(AdminError::BadArgument("no uid to look up".to_owned())),
            false => self.locate_all(&scope, &uids).await,
        };

        self.finish(caller, "player_status", &scope, target, located)
            .await
    }

    /// `kind` 0 lists every kind.
    pub async fn list_servers(
        &self,
        caller: &Caller,
        region: Option<Region>,
        kind: u32,
    ) -> Result<Vec<ServerInfo>, AdminError> {
        let scope = self.scope(region.as_ref());
        let listed = self.servers(&scope, kind).await;

        self.finish(caller, "list_servers", &scope, None, listed)
            .await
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

    async fn finish<T>(
        &self,
        caller: &Caller,
        op: &str,
        scope: &Scope,
        target: Option<Uid>,
        result: Result<T, AdminError>,
    ) -> Result<T, AdminError> {
        let outcome = match &result {
            Ok(_) => "ok".to_owned(),
            Err(error) => error.to_string(),
        };
        let entry = AuditEntry {
            at_ms: UnixMillis::now().0,
            caller: caller.to_string(),
            op: op.to_owned(),
            region: scope.as_str().to_owned(),
            target_uid: target.map_or(0, |uid| uid.0),
            outcome,
            ..AuditEntry::default()
        };
        self.audit(entry).await;

        result
    }

    fn scope(&self, region: Option<&Region>) -> Scope {
        match region {
            Some(region) => Scope::Region(region.clone()),
            None => self.broker.scope().clone(),
        }
    }

    async fn ask<Q: Message, R: Message>(
        &self,
        route: Result<Route<Q, R>, crate::subject::SubjectError>,
        request: &Q,
        service: &'static str,
    ) -> Result<R, AdminError> {
        let route = route.map_err(|error| AdminError::Internal(error.to_string()))?;
        let context = Context::new_trace();
        let rsp = self.broker.request(&route, request, &context).await;

        rsp.map_err(|error| broker_error(service, error))
    }

    async fn route(
        &self,
        scope: &Scope,
        request: &AdminRequest,
    ) -> Result<Vec<String>, AdminError> {
        let Some(op) = &request.op.op else {
            return Err(AdminError::BadArgument("the op is unset".to_owned()));
        };
        match (op, request.target) {
            (admin_op::Op::OnlineCount(_), _) => self.online_count(scope).await,
            (admin_op::Op::Announce(announce), _) => self.announce(scope, announce).await,
            (_, None) => Err(AdminError::BadArgument(
                "the op needs a target player".to_owned(),
            )),
            (admin_op::Op::Kick(_), Some(uid)) => self.kick(scope, uid).await,
            (admin_op::Op::SendMail(mail), Some(uid)) => self.send_mail(scope, uid, mail).await,
            (admin_op::Op::GrantItems(grant), Some(uid)) => {
                match self.on_game(scope, uid, request).await {
                    Err(AdminError::PlayerOffline(offline)) if offline == uid => {
                        self.queue_grant(scope, uid, grant).await
                    }
                    ran => ran,
                }
            }
            (_, Some(uid)) => self.on_game(scope, uid, request).await,
        }
    }

    async fn kick(&self, scope: &Scope, uid: Uid) -> Result<Vec<String>, AdminError> {
        let request = KickPlayerReq {
            uid: uid.0,
            reason: CloseReason::ServerKick.code(),
            ..KickPlayerReq::default()
        };
        let rsp = self
            .ask(node::PLAYER_KICK.to(scope), &request, "node")
            .await?;
        check(rsp.retcode)?;
        if rsp.outcome == KickOutcome::NOT_ONLINE {
            return Err(AdminError::PlayerOffline(uid));
        }

        Ok(vec![format!("kicked {uid}")])
    }

    async fn online_count(&self, scope: &Scope) -> Result<Vec<String>, AdminError> {
        let request = OnlineCountReq::default();
        let rsp = self
            .ask(node::PLAYER_COUNT.to(scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        let mut lines = vec![format!("{} online", rsp.total)];
        for game in &rsp.games {
            let (id, online, saving) = (game.game_id, game.online, game.save_wait);
            lines.push(format!("game {id}: {online} online, {saving} saving"));
        }

        Ok(lines)
    }

    async fn announce(&self, scope: &Scope, op: &AnnounceOp) -> Result<Vec<String>, AdminError> {
        let route = game::SERVER_ANNOUNCE.to(scope);
        let route = route.map_err(|error| AdminError::Internal(error.to_string()))?;
        let announce = ServerAnnounce {
            text: op.text.clone(),
            seconds: op.seconds,
            config_id: rand::random_range(1..=u32::MAX),
            ..ServerAnnounce::default()
        };
        let context = Context::new_trace();
        let published = self.broker.publish(&route, &announce, &context).await;
        published.map_err(|error| broker_error("game", error))?;

        Ok(vec!["announced".to_owned()])
    }

    async fn send_mail(
        &self,
        scope: &Scope,
        uid: Uid,
        op: &SendMailOp,
    ) -> Result<Vec<String>, AdminError> {
        let partition = self.partition_of(scope, uid).await?;
        let request = SendMailReq {
            to_uid: uid.0,
            mail: Some(mail_body_of(op)),
            ..SendMailReq::default()
        };
        let route = multi::MAIL_SEND.to(scope, partition.0);
        let rsp = self.ask(route, &request, "multi").await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => Ok(vec![format!("mail {} sent to {uid}", rsp.mail_id)]),
            Retcode::PLAYER_NOT_EXIST => Err(AdminError::NotFound(format!("player {uid}"))),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    /// Queued by multi for the next login; a maybe-queued add is resent once under the same id.
    async fn queue_grant(
        &self,
        scope: &Scope,
        uid: Uid,
        op: &GrantItemsOp,
    ) -> Result<Vec<String>, AdminError> {
        let partition = self.partition_of(scope, uid).await?;
        let grant = GrantItems {
            items: op.items.clone(),
            reason: GM_REASON,
            ..GrantItems::default()
        };
        let request = AddOfflineOpReq {
            uid: uid.0,
            op: Some(OfflineOp {
                op: Some(offline_op::Op::GrantItems(grant)),
                ..OfflineOp::default()
            }),
            request_id: rand::random::<u64>().max(1),
            ..AddOfflineOpReq::default()
        };
        let route = multi::OFFLINE_OP_ADD.to(scope, partition.0);
        let route = route.map_err(|error| AdminError::Internal(error.to_string()))?;

        let context = Context::new_trace();
        let mut sent = self.broker.request(&route, &request, &context).await;
        if sent.as_ref().is_err_and(maybe_queued) {
            sent = self.broker.request(&route, &request, &context).await;
        }
        let rsp = sent.map_err(|error| broker_error("multi", error))?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => Ok(vec!["queued for next login".to_owned()]),
            Retcode::PLAYER_NOT_EXIST => Err(AdminError::NotFound(format!("player {uid}"))),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    async fn partition_of(&self, scope: &Scope, uid: Uid) -> Result<Partition, AdminError> {
        let servers = self
            .servers(scope, u32::from(ServiceKind::Multi as u8))
            .await?;
        let map = PartitionMap::from_servers(&servers)
            .ok_or_else(|| AdminError::Unavailable("multi".to_owned()))?;

        Ok(map.of_uid(uid))
    }

    async fn servers(&self, scope: &Scope, kind: u32) -> Result<Vec<ServerInfo>, AdminError> {
        let request = ListServersReq {
            kind,
            ..ListServersReq::default()
        };
        let rsp = self
            .ask(node::SERVER_LIST.to(scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp.servers)
    }

    /// The target's game when it registered the command, else the lowest that did.
    async fn run_line(
        &self,
        caller: &Caller,
        scope: &Scope,
        request: RunCommandReq,
    ) -> Result<Vec<String>, AdminError> {
        let Some(name) = request.line.split_whitespace().next() else {
            return Err(AdminError::BadArgument(
                "the command line is empty".to_owned(),
            ));
        };
        let games = self.command_servers(scope, name, false).await?;
        let Some(&lowest) = games.iter().min() else {
            return Err(AdminError::UnknownCommand(name.to_owned()));
        };

        let target = Uid(request.target_uid);
        let holding = match request.target_uid {
            0 => None,
            _ => self.locate(scope, target).await?,
        };
        let registered = holding.filter(|game| games.contains(&game.get()));
        let game = registered.or(ServerId::new(lowest));
        let game = game.ok_or_else(|| AdminError::Internal("node listed game 0".to_owned()))?;

        let request = RunCommandReq {
            caller: Some(CallerInfo::from(caller)),
            ..request
        };
        let rsp = self
            .ask(game::ADMIN_RUN.to(scope, game), &request, "game")
            .await?;

        AdminError::from_run_rsp(target, rsp)
    }

    async fn create(
        &self,
        held: &PermissionSet,
        request: &CreateAccountReq,
    ) -> Result<AccountInfo, AdminError> {
        if !request.permissions.trim().is_empty() {
            let granted = parse_set(&request.permissions)?;
            check_grant(held, &granted, &PermissionSet::empty())?;
        }
        let route = sdk::ACCOUNT_CREATE.to(self.broker.scope());
        let rsp = self.ask(route, request, "sdk").await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => answered(rsp.account),
            Retcode::FAIL => Err(AdminError::BadArgument(rsp.reason)),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    /// The current set is read first: nobody rewrites the set of someone above them.
    async fn write_permissions(
        &self,
        held: &PermissionSet,
        request: &SetPermissionsReq,
    ) -> Result<AccountInfo, AdminError> {
        let granted = parse_set(&request.permissions)?;
        let id = request.account_id;
        let current = GetAccountReq {
            key: Some(get_account_req::Key::AccountId(id)),
            ..GetAccountReq::default()
        };
        let current = self.read_account(&current).await?;
        let current = PermissionSet::parse(&current.permissions).map_err(|error| {
            AdminError::Internal(format!("account {id} holds an unreadable set: {error}"))
        })?;
        check_grant(held, &granted, &current)?;

        let write = SetPermissionsReq {
            account_id: id,
            permissions: granted.to_db_string(),
            ..SetPermissionsReq::default()
        };
        let route = sdk::ACCOUNT_SET_PERMISSIONS.to(self.broker.scope());
        let rsp = self.ask(route, &write, "sdk").await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => answered(rsp.account),
            Retcode::ACCOUNT_NOT_EXIST => Err(AdminError::NotFound(format!("account {id}"))),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    async fn read_account(&self, request: &GetAccountReq) -> Result<AccountInfo, AdminError> {
        let Some(key) = account_key(request) else {
            return Err(AdminError::BadArgument(
                "no account id or username".to_owned(),
            ));
        };
        let route = sdk::ACCOUNT_GET.to(self.broker.scope());
        let rsp = self.ask(route, request, "sdk").await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => answered(rsp.account),
            Retcode::ACCOUNT_NOT_EXIST => Err(AdminError::NotFound(format!("account {key}"))),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    async fn find(
        &self,
        scope: &Scope,
        request: &FindPlayerReq,
    ) -> Result<Vec<PlayerRowSummary>, AdminError> {
        let rsp = self
            .ask(dbgate::PLAYER_FIND.to(scope), request, "dbgate")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp.players)
    }

    /// The target's game runs it; a move between locate and call locates again.
    async fn on_game(
        &self,
        scope: &Scope,
        uid: Uid,
        request: &AdminRequest,
    ) -> Result<Vec<String>, AdminError> {
        for _ in 0..LOCATE_ATTEMPTS {
            let game = self
                .locate(scope, uid)
                .await?
                .ok_or(AdminError::PlayerOffline(uid))?;
            if let Some(admin_op::Op::Custom(custom)) = &request.op.op {
                self.require_registered(scope, &custom.name, game).await?;
            }
            match self.send(scope, game, uid, request).await {
                Err(AdminError::NotHere) => continue,
                sent => return sent,
            }
        }
        Err(AdminError::PlayerOffline(uid))
    }

    async fn locate_all(
        &self,
        scope: &Scope,
        uids: &[Uid],
    ) -> Result<Vec<PlayerLocation>, AdminError> {
        let request = LocatePlayersReq {
            uids: uids.iter().map(|uid| uid.0).collect(),
            ..LocatePlayersReq::default()
        };
        let rsp = self
            .ask(node::PLAYER_LOCATE.to(scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp.players)
    }

    /// The game holding `uid` online; save-wait and unknown count as offline.
    async fn locate(&self, scope: &Scope, uid: Uid) -> Result<Option<ServerId>, AdminError> {
        let players = self.locate_all(scope, &[uid]).await?;
        let online = players
            .iter()
            .find(|player| player.uid == uid.0 && player.presence == PlayerPresence::ONLINE);

        Ok(online.and_then(|player| ServerId::new(player.game_id)))
    }

    async fn command_servers(
        &self,
        scope: &Scope,
        name: &str,
        names_only: bool,
    ) -> Result<Vec<u32>, AdminError> {
        let request = CommandServersReq {
            name: name.to_owned(),
            names_only,
            ..CommandServersReq::default()
        };
        let rsp = self
            .ask(node::COMMAND_SERVERS.to(scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp.server_ids)
    }

    /// Names only: another game's alias may be this name, and that game would not run it.
    async fn require_registered(
        &self,
        scope: &Scope,
        name: &str,
        game: ServerId,
    ) -> Result<(), AdminError> {
        let servers = self.command_servers(scope, name, true).await?;
        if servers.contains(&game.get()) {
            return Ok(());
        }

        let game = game.get();
        Err(AdminError::UnknownCommand(format!(
            "{name} is not registered on game {game}"
        )))
    }

    async fn send(
        &self,
        scope: &Scope,
        game: ServerId,
        uid: Uid,
        request: &AdminRequest,
    ) -> Result<Vec<String>, AdminError> {
        let command = AdminCommandReq {
            uid: uid.0,
            caller: Some(CallerInfo::from(&request.caller)),
            op: Some(request.op.clone()),
            ..AdminCommandReq::default()
        };
        let route = game::ADMIN_COMMAND.to(scope, game);
        let rsp = self.ask(route, &command, "game").await?;

        AdminError::from_command_rsp(uid, rsp)
    }
}

/// The first locate and one more after a `NotHere`.
const LOCATE_ATTEMPTS: usize = 2;

const GM_REASON: u32 = ActionReasonType::GM.0.cast_unsigned();

/// The op's name in audit rows.
pub fn op_name(op: Option<&admin_op::Op>) -> &'static str {
    match op {
        Some(admin_op::Op::GrantItems(_)) => "grant_items",
        Some(admin_op::Op::Teleport(_)) => "teleport",
        Some(admin_op::Op::Spawn(_)) => "spawn",
        Some(admin_op::Op::SetProp(_)) => "set_prop",
        Some(admin_op::Op::Quest(_)) => "quest",
        Some(admin_op::Op::Heal(_)) => "heal",
        Some(admin_op::Op::Kick(_)) => "kick",
        Some(admin_op::Op::OnlineCount(_)) => "online_count",
        Some(admin_op::Op::Announce(_)) => "announce",
        Some(admin_op::Op::SendMail(_)) => "send_mail",
        Some(admin_op::Op::Custom(_)) => "custom",
        Some(admin_op::Op::Godmode(_)) => "godmode",
        None => "none",
    }
}

fn account_key(request: &GetAccountReq) -> Option<String> {
    match &request.key {
        Some(get_account_req::Key::AccountId(id)) => Some(id.to_string()),
        Some(get_account_req::Key::Username(username)) => Some(username.clone()),
        None => None,
    }
}

fn parse_set(text: &str) -> Result<PermissionSet, AdminError> {
    PermissionSet::parse(text).map_err(|error| AdminError::BadArgument(error.to_string()))
}

fn answered(account: Option<AccountInfo>) -> Result<AccountInfo, AdminError> {
    account.ok_or_else(|| AdminError::Internal("sdk answered without the account".to_owned()))
}

fn mail_body_of(op: &SendMailOp) -> MailBody {
    let text = MailText {
        title: op.title.clone(),
        content: op.content.clone(),
        sender: op.sender.clone(),
        ..MailText::default()
    };
    let items = op.items.iter().map(|item| MailAttachment {
        item: Some(item.clone()),
        ..MailAttachment::default()
    });
    MailBody {
        content: Some(mail_body::Content::Text(text)),
        items: items.collect(),
        expire_days: op.expire_days,
        ..MailBody::default()
    }
}

fn check(retcode: i32) -> Result<(), AdminError> {
    match Retcode(retcode) {
        retcode if retcode.is_success() => Ok(()),
        retcode => Err(AdminError::Rejected(retcode)),
    }
}

/// Multi may have queued the op, and dbgate drops a resend under the same request id.
fn maybe_queued(error: &BrokerError) -> bool {
    matches!(
        error,
        BrokerError::Timeout { .. }
            | BrokerError::Remote {
                status: FailStatus::Unavailable,
                ..
            }
    )
}

fn broker_error(service: &'static str, error: BrokerError) -> AdminError {
    match error {
        BrokerError::NoResponders { .. } | BrokerError::Closed => {
            AdminError::Unavailable(service.to_owned())
        }
        BrokerError::Timeout { .. } => AdminError::Timeout(service.to_owned()),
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
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::task::JoinHandle;

    use super::*;
    use crate::admin::{CustomOp, KickOp, OnlineCountOp, TeleportOp};
    use crate::config::BrokerConfig;
    use crate::identity::Identity;
    use crate::in_process::InProcessBus;
    use crate::incoming::Service;
    use crate::proto::{
        AddOfflineOpRsp, AdminCommandRsp, AdminErrorCode, AdminOp, AppendAuditRsp,
        CommandServersRsp, CreateAccountRsp, FindPlayerRsp, GetAccountRsp, KickPlayerRsp,
        ListServersRsp, LocatePlayersRsp, OnlineCountRsp, RunCommandRsp, SendMailRsp,
        SetPermissionsRsp, online_count_rsp,
    };
    use crate::subject::{Delivery, QueueGroup};

    const UID: Uid = Uid(100_000_001);

    fn broker_in(bus: &InProcessBus, region: &str, kind: ServiceKind, id: u32) -> Broker {
        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(Region::new(region).unwrap()),
        };
        let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
        broker_in(bus, "dev", kind, id)
    }

    fn queue(kind: ServiceKind) -> Delivery {
        Delivery::Queue(QueueGroup::service(kind))
    }

    /// Answers every request on the route `pick` builds with `answer`, and keeps each one.
    async fn fake<Q, R>(
        server: Broker,
        pick: impl FnOnce(&Broker) -> Route<Q, R>,
        answer: impl Fn(&Q) -> R + Send + 'static,
    ) -> UnboundedReceiver<Q>
    where
        Q: Message + Clone + Send + Sync + 'static,
        R: Message + Send + Sync + 'static,
    {
        let route = pick(&server);
        let mut service = server.serve(&route, Delivery::Fanout).await.unwrap();
        let (seen, received) = unbounded_channel();
        tokio::spawn(async move {
            while let Some(request) = service.next().await {
                let reply = answer(&request.message);
                let _ = seen.send(request.message.clone());
                request.reply(&reply).await.unwrap();
            }
        });
        received
    }

    fn console() -> Caller {
        Caller::Console {
            server: ServerId::new(1).unwrap(),
        }
    }

    fn token() -> Caller {
        Caller::Token("ops".to_owned())
    }

    fn set(text: &str) -> PermissionSet {
        PermissionSet::parse(text).unwrap()
    }

    fn request(op: admin_op::Op) -> AdminRequest {
        AdminRequest {
            caller: console(),
            region: None,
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

    fn teleport() -> AdminRequest {
        request(admin_op::Op::Teleport(TeleportOp::default()))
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
    ) -> UnboundedReceiver<CommandServersReq> {
        let answer = move |_: &CommandServersReq| CommandServersRsp {
            server_ids: servers.clone(),
            ..CommandServersRsp::default()
        };
        let node = broker(bus, ServiceKind::Node, 1);
        fake(node, |node| node.route(&node::COMMAND_SERVERS), answer).await
    }

    /// Lists one multi with `count` partitions.
    async fn multi_servers(bus: &InProcessBus, count: u16) -> UnboundedReceiver<ListServersReq> {
        let multi = ServerInfo {
            kind: u32::from(ServiceKind::Multi as u8),
            server_id: 1,
            endpoints: vec![PartitionMap::new(count.try_into().unwrap()).endpoint(&[])],
            ..ServerInfo::default()
        };
        let answer = move |_: &ListServersReq| ListServersRsp {
            servers: vec![multi.clone()],
            ..ListServersRsp::default()
        };
        let node = broker(bus, ServiceKind::Node, 1);
        fake(node, |node| node.route(&node::SERVER_LIST), answer).await
    }

    /// The partition owning `UID` among `multi_servers(bus, 2)`.
    fn owner() -> Partition {
        PartitionMap::new(2.try_into().unwrap()).of_uid(UID)
    }

    /// Answers `offline_op.add` on `owner()` with `retcode`, and keeps each add.
    async fn offline_adds(
        bus: &InProcessBus,
        retcode: Retcode,
    ) -> UnboundedReceiver<AddOfflineOpReq> {
        let answer = move |_: &AddOfflineOpReq| AddOfflineOpRsp {
            retcode: retcode.0,
            ..AddOfflineOpRsp::default()
        };
        let multi = broker(bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::OFFLINE_OP_ADD, owner().0);
        fake(multi, pick, answer).await
    }

    async fn game(bus: &InProcessBus, id: u32) -> Service<AdminCommandReq, AdminCommandRsp> {
        let game = broker(bus, ServiceKind::Game, id);
        let route = game.route_to(&game::ADMIN_COMMAND, ServerId::new(id).unwrap());
        game.serve(&route, Delivery::Fanout).await.unwrap()
    }

    /// Answers `admin.run` on game `id` with one line naming the game.
    async fn runner(bus: &InProcessBus, id: u32) -> UnboundedReceiver<RunCommandReq> {
        let answer = move |_: &RunCommandReq| RunCommandRsp {
            output: vec![format!("ran on {id}")],
            ..RunCommandRsp::default()
        };
        let game = broker(bus, ServiceKind::Game, id);
        let pick = move |game: &Broker| game.route_to(&game::ADMIN_RUN, ServerId::new(id).unwrap());
        fake(game, pick, answer).await
    }

    async fn audits(bus: &InProcessBus) -> Service<AppendAuditReq, AppendAuditRsp> {
        let sdk = broker(bus, ServiceKind::Sdk, 1);
        let route = sdk.route(&sdk::AUDIT_APPEND);
        sdk.serve(&route, queue(ServiceKind::Sdk)).await.unwrap()
    }

    /// Accepts every audit row, so a test that ignores them never waits out the timeout.
    async fn answered_audits(bus: &InProcessBus) -> UnboundedReceiver<AppendAuditReq> {
        let sdk = broker(bus, ServiceKind::Sdk, 1);
        let pick = |sdk: &Broker| sdk.route(&sdk::AUDIT_APPEND);
        fake(sdk, pick, |_| AppendAuditRsp::default()).await
    }

    /// Answers `account.get` with an account holding `permissions`, or none for `None`.
    async fn accounts(
        bus: &InProcessBus,
        permissions: Option<&str>,
    ) -> UnboundedReceiver<GetAccountReq> {
        let account = permissions.map(account);
        let answer = move |_: &GetAccountReq| match &account {
            Some(account) => GetAccountRsp {
                account: Some(account.clone()),
                ..GetAccountRsp::default()
            },
            None => GetAccountRsp {
                retcode: Retcode::ACCOUNT_NOT_EXIST.0,
                ..GetAccountRsp::default()
            },
        };
        let sdk = broker(bus, ServiceKind::Sdk, 1);
        fake(sdk, |sdk| sdk.route(&sdk::ACCOUNT_GET), answer).await
    }

    /// Answers `account.set_permissions` with the account now holding the asked set.
    async fn permission_writes(bus: &InProcessBus) -> UnboundedReceiver<SetPermissionsReq> {
        let answer = |request: &SetPermissionsReq| SetPermissionsRsp {
            account: Some(account(&request.permissions)),
            ..SetPermissionsRsp::default()
        };
        let sdk = broker(bus, ServiceKind::Sdk, 1);
        fake(sdk, |sdk| sdk.route(&sdk::ACCOUNT_SET_PERMISSIONS), answer).await
    }

    fn account(permissions: &str) -> AccountInfo {
        AccountInfo {
            account_id: 7,
            username: "alice".to_owned(),
            permissions: permissions.to_owned(),
            ..AccountInfo::default()
        }
    }

    fn router(bus: &InProcessBus) -> AdminRouter {
        AdminRouter::new(broker(bus, ServiceKind::Admin, 9))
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

    fn run_line(line: &str, target: Uid) -> RunCommandReq {
        RunCommandReq {
            permissions: "command.*".to_owned(),
            target_uid: target.0,
            line: line.to_owned(),
            ..RunCommandReq::default()
        }
    }

    #[tokio::test]
    async fn an_online_grant_goes_to_the_game_holding_the_player() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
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
            let _audits = answered_audits(&bus).await;
            let ran = router(&bus).run(teleport()).await;

            assert_eq!(ran, Err(AdminError::PlayerOffline(UID)), "{presence:?}");
        }
    }

    #[tokio::test]
    async fn an_offline_grant_is_queued_through_multi() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::SAVE_WAIT, 2)]).await;
        let _servers = multi_servers(&bus, 2).await;
        let mut adds = offline_adds(&bus, Retcode::SUCC).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).run(give()).await;

        assert_eq!(ran.unwrap().lines, ["queued for next login"]);
        let added = adds.recv().await.unwrap();
        assert_eq!(added.uid, UID.0);
        let Some(offline_op::Op::GrantItems(grant)) = added.op.unwrap().op else {
            panic!("multi got another op");
        };
        let item = grant.items[0].clone();
        assert_eq!((item.item, item.count), (202, 1000));
        assert_eq!(grant.reason, GM_REASON);
    }

    #[tokio::test]
    async fn an_offline_grant_the_queue_refuses_carries_multis_retcode() {
        let refusals = [
            (
                Retcode::PLAYER_NOT_EXIST,
                AdminError::NotFound(format!("player {UID}")),
            ),
            (
                Retcode::OFFLINE_OP_FULL_LENGTH,
                AdminError::Rejected(Retcode::OFFLINE_OP_FULL_LENGTH),
            ),
        ];
        for (retcode, refused) in refusals {
            let bus = InProcessBus::new();
            let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
            let _servers = multi_servers(&bus, 2).await;
            let _adds = offline_adds(&bus, retcode).await;
            let _audits = answered_audits(&bus).await;

            let ran = router(&bus).run(give()).await;

            assert_eq!(ran, Err(refused), "{retcode:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unsettled_offline_add_is_resent_once_under_the_same_request_id() {
        for unsettled in [None, Some(FailStatus::Unavailable)] {
            let bus = InProcessBus::new();
            let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
            let _servers = multi_servers(&bus, 2).await;
            let multi = broker(&bus, ServiceKind::Multi, 1);
            let route = multi.route_part(&multi::OFFLINE_OP_ADD, owner().0);
            let mut adds = multi.serve(&route, Delivery::Fanout).await.unwrap();
            let _audits = answered_audits(&bus).await;
            let router = router(&bus);

            let multi = tokio::spawn(async move {
                let first = adds.next().await.unwrap();
                let mut ids = vec![first.message.request_id];
                if let Some(status) = unsettled {
                    first.fail(status, "op maybe queued").await.unwrap();
                }
                let second = adds.next().await.unwrap();
                ids.push(second.message.request_id);
                second.reply(&AddOfflineOpRsp::default()).await.unwrap();

                ids
            });

            let ran = router.run(give()).await;

            assert_eq!(
                ran.unwrap().lines,
                ["queued for next login"],
                "{unsettled:?}"
            );
            let ids = multi.await.unwrap();
            assert_ne!(ids[0], 0);
            assert_eq!(ids[1], ids[0], "{unsettled:?}");
        }
    }

    #[tokio::test]
    async fn an_unknown_uid_is_player_offline() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).run(teleport()).await;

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
        let _audits = answered_audits(&bus).await;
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
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(teleport()).await });
        answer(&mut game, not_here()).await;
        answer(&mut game, not_here()).await;

        assert_eq!(run.await.unwrap(), Err(AdminError::PlayerOffline(UID)));
    }

    #[tokio::test]
    async fn a_grant_after_a_second_not_here_is_queued_through_multi() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _servers = multi_servers(&bus, 2).await;
        let mut adds = offline_adds(&bus, Retcode::SUCC).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(give()).await });
        answer(&mut game, not_here()).await;
        answer(&mut game, not_here()).await;

        assert_eq!(run.await.unwrap().unwrap().lines, ["queued for next login"]);
        assert_eq!(adds.recv().await.unwrap().uid, UID.0);
        assert!(adds.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_rejected_op_carries_the_games_retcode() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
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
        let mut asked = command_servers(&bus, vec![1, 2]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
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
        let _asked = command_servers(&bus, vec![1, 3]).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).run(custom("rain")).await;

        let unknown = AdminError::UnknownCommand("rain is not registered on game 2".to_owned());
        assert_eq!(ran, Err(unknown));
    }

    #[tokio::test]
    async fn an_op_without_a_target_or_a_variant_is_a_bad_argument() {
        let bus = InProcessBus::new();
        let _audits = answered_audits(&bus).await;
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
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).run(give()).await;

        assert_eq!(ran, Err(AdminError::Unavailable("node".to_owned())));
    }

    #[tokio::test]
    async fn kick_goes_through_node_with_the_server_kick_reason() {
        let bus = InProcessBus::new();
        let answer = |_: &KickPlayerReq| KickPlayerRsp {
            outcome: KickOutcome::KICKED,
            ..KickPlayerRsp::default()
        };
        let node = broker(&bus, ServiceKind::Node, 1);
        let mut kicks = fake(node, |node| node.route(&node::PLAYER_KICK), answer).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .run(request(admin_op::Op::Kick(KickOp::default())))
            .await;

        assert_eq!(ran.unwrap().lines, ["kicked 100000001"]);
        let kick = kicks.recv().await.unwrap();
        assert_eq!(
            (kick.uid, kick.reason),
            (UID.0, CloseReason::ServerKick.code())
        );
    }

    #[tokio::test]
    async fn kick_of_an_offline_player_is_player_offline() {
        let bus = InProcessBus::new();
        let answer = |_: &KickPlayerReq| KickPlayerRsp {
            outcome: KickOutcome::NOT_ONLINE,
            ..KickPlayerRsp::default()
        };
        let node = broker(&bus, ServiceKind::Node, 1);
        let _kicks = fake(node, |node| node.route(&node::PLAYER_KICK), answer).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .run(request(admin_op::Op::Kick(KickOp::default())))
            .await;

        assert_eq!(ran, Err(AdminError::PlayerOffline(UID)));
    }

    #[tokio::test]
    async fn online_count_prints_the_total_then_each_game() {
        let bus = InProcessBus::new();
        let answer = |_: &OnlineCountReq| OnlineCountRsp {
            total: 3,
            games: vec![online_count_rsp::PerGame {
                game_id: 1,
                online: 3,
                save_wait: 1,
                ..online_count_rsp::PerGame::default()
            }],
            ..OnlineCountRsp::default()
        };
        let node = broker(&bus, ServiceKind::Node, 1);
        let _counts = fake(node, |node| node.route(&node::PLAYER_COUNT), answer).await;
        let _audits = answered_audits(&bus).await;
        let count = AdminRequest {
            target: None,
            ..request(admin_op::Op::OnlineCount(OnlineCountOp::default()))
        };

        let ran = router(&bus).run(count).await;

        assert_eq!(
            ran.unwrap().lines,
            ["3 online", "game 1: 3 online, 1 saving"]
        );
    }

    #[tokio::test]
    async fn announce_publishes_one_topic_with_a_nonzero_config_id() {
        let bus = InProcessBus::new();
        let game = broker(&bus, ServiceKind::Game, 1);
        let topic = game.topic(&game::SERVER_ANNOUNCE);
        let mut announces = game.subscribe(&topic, Delivery::Fanout).await.unwrap();
        let _audits = answered_audits(&bus).await;
        let announce = AdminRequest {
            target: None,
            ..request(admin_op::Op::Announce(AnnounceOp {
                text: "Restart soon".to_owned(),
                seconds: 60,
                ..AnnounceOp::default()
            }))
        };

        let ran = router(&bus).run(announce).await;

        assert!(ran.is_ok());
        let sent = announces.next().await.unwrap().message;
        assert_eq!((sent.text.as_str(), sent.seconds), ("Restart soon", 60));
        assert_ne!(sent.config_id, 0);
    }

    #[tokio::test]
    async fn mail_goes_to_the_partition_owning_the_uid() {
        let bus = InProcessBus::new();
        let _servers = multi_servers(&bus, 2).await;
        let answer = |_: &SendMailReq| SendMailRsp {
            mail_id: 5,
            ..SendMailRsp::default()
        };
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let owner = PartitionMap::new(2.try_into().unwrap()).of_uid(UID);
        let pick = move |multi: &Broker| multi.route_part(&multi::MAIL_SEND, owner.0);
        let mut mails = fake(multi, pick, answer).await;
        let _audits = answered_audits(&bus).await;
        let mail = request(admin_op::Op::SendMail(SendMailOp {
            title: "Hi".to_owned(),
            content: "Welcome".to_owned(),
            sender: "Ops".to_owned(),
            items: vec![
                ItemCount {
                    item: ItemId(202),
                    count: 10,
                }
                .into(),
            ],
            expire_days: 7,
            ..SendMailOp::default()
        }));

        let ran = router(&bus).run(mail).await;

        assert_eq!(ran.unwrap().lines, ["mail 5 sent to 100000001"]);
        let sent = mails.recv().await.unwrap();
        assert_eq!(sent.to_uid, UID.0);
        let body = sent.mail.unwrap();
        let Some(mail_body::Content::Text(text)) = body.content else {
            panic!("the mail is not a text mail");
        };
        assert_eq!(
            (text.title.as_str(), text.content.as_str()),
            ("Hi", "Welcome")
        );
        assert_eq!(text.sender, "Ops");
        assert_eq!(body.items[0].item.as_ref().unwrap().count, 10);
        assert_eq!(body.expire_days, 7);
    }

    #[tokio::test]
    async fn mail_to_an_unknown_player_is_not_found() {
        let bus = InProcessBus::new();
        let _servers = multi_servers(&bus, 1).await;
        let answer = |_: &SendMailReq| SendMailRsp {
            retcode: Retcode::PLAYER_NOT_EXIST.0,
            ..SendMailRsp::default()
        };
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let _mails = fake(
            multi,
            |multi| multi.route_part(&multi::MAIL_SEND, 0),
            answer,
        )
        .await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .run(request(admin_op::Op::SendMail(SendMailOp::default())))
            .await;

        assert_eq!(
            ran,
            Err(AdminError::NotFound("player 100000001".to_owned()))
        );
    }

    #[tokio::test]
    async fn a_named_region_routes_every_call_to_that_region() {
        let bus = InProcessBus::new();
        let answer = |_: &LocatePlayersReq| located(PlayerPresence::ONLINE, 2);
        let east_node = broker_in(&bus, "east", ServiceKind::Node, 1);
        let _locates = fake(east_node, |node| node.route(&node::PLAYER_LOCATE), answer).await;
        let east_game = broker_in(&bus, "east", ServiceKind::Game, 2);
        let pick = |game: &Broker| game.route_to(&game::ADMIN_COMMAND, ServerId::new(2).unwrap());
        let _commands = fake(east_game, pick, |_| output("gave in east")).await;
        let mut audits = audits(&bus).await;
        let router = router(&bus);
        let east = AdminRequest {
            region: Some(Region::new("east").unwrap()),
            ..give()
        };

        let run = tokio::spawn(async move { router.run(east).await });
        let append = audits.next().await.unwrap();
        let region = append.message.entry.clone().unwrap().region;
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        assert_eq!(run.await.unwrap().unwrap().lines, ["gave in east"]);
        assert_eq!(region, "east");
    }

    #[tokio::test]
    async fn run_command_goes_to_the_lowest_game_that_registered_the_command() {
        let bus = InProcessBus::new();
        let mut asked = command_servers(&bus, vec![3, 2]).await;
        let mut second = runner(&bus, 2).await;
        let _third = runner(&bus, 3).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .run_command(&token(), None, run_line("rain 30", Uid(0)))
            .await;

        assert_eq!(ran.unwrap().lines, ["ran on 2"]);
        let ask = asked.recv().await.unwrap();
        assert_eq!(ask.name, "rain");
        assert!(!ask.names_only);
        let sent = second.recv().await.unwrap();
        assert_eq!(sent.line, "rain 30");
        assert_eq!(sent.permissions, "command.*");
        assert_eq!(Caller::try_from(sent.caller.as_ref().unwrap()), Ok(token()));
    }

    #[tokio::test]
    async fn run_command_prefers_the_registered_game_holding_the_target() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 3)]).await;
        let _asked = command_servers(&bus, vec![2, 3]).await;
        let _second = runner(&bus, 2).await;
        let _third = runner(&bus, 3).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .run_command(&token(), None, run_line("rain 30", UID))
            .await;

        assert_eq!(ran.unwrap().lines, ["ran on 3"]);
    }

    #[tokio::test]
    async fn run_command_for_a_command_no_game_registered_is_unknown_command() {
        let bus = InProcessBus::new();
        let _asked = command_servers(&bus, Vec::new()).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .run_command(&token(), None, run_line("rain 30", Uid(0)))
            .await;

        assert_eq!(ran, Err(AdminError::UnknownCommand("rain".to_owned())));
    }

    #[tokio::test]
    async fn an_empty_command_line_is_a_bad_argument() {
        let bus = InProcessBus::new();
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .run_command(&token(), None, run_line("  ", Uid(0)))
            .await;

        assert!(matches!(ran, Err(AdminError::BadArgument(_))), "{ran:?}");
    }

    #[tokio::test]
    async fn create_account_passes_the_request_to_sdk() {
        let bus = InProcessBus::new();
        let answer = |request: &CreateAccountReq| CreateAccountRsp {
            account: Some(account(&request.permissions)),
            ..CreateAccountRsp::default()
        };
        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let mut creates = fake(sdk, |sdk| sdk.route(&sdk::ACCOUNT_CREATE), answer).await;
        let _audits = answered_audits(&bus).await;
        let create = CreateAccountReq {
            username: "alice".to_owned(),
            password: "hunter22".to_owned(),
            permissions: "command.give".to_owned(),
            ..CreateAccountReq::default()
        };

        let created = router(&bus)
            .create_account(&token(), &set("command.*"), create.clone())
            .await;

        assert_eq!(created.unwrap().username, "alice");
        assert_eq!(creates.recv().await.unwrap(), create);
    }

    #[tokio::test]
    async fn a_failed_create_is_a_bad_argument_with_its_reason() {
        let bus = InProcessBus::new();
        let answer = |_: &CreateAccountReq| CreateAccountRsp {
            retcode: Retcode::FAIL.0,
            reason: "username taken".to_owned(),
            ..CreateAccountRsp::default()
        };
        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let _creates = fake(sdk, |sdk| sdk.route(&sdk::ACCOUNT_CREATE), answer).await;
        let _audits = answered_audits(&bus).await;

        let created = router(&bus)
            .create_account(&token(), &set("*"), CreateAccountReq::default())
            .await;

        assert_eq!(
            created,
            Err(AdminError::BadArgument("username taken".to_owned()))
        );
    }

    #[tokio::test]
    async fn create_account_is_refused_when_the_caller_does_not_cover_the_permissions() {
        let bus = InProcessBus::new();
        let _audits = answered_audits(&bus).await;
        let create = CreateAccountReq {
            username: "alice".to_owned(),
            permissions: "*".to_owned(),
            ..CreateAccountReq::default()
        };

        let created = router(&bus)
            .create_account(&token(), &set("admin.account.create"), create)
            .await;

        assert_eq!(created, Err(AdminError::PermissionDenied("*".to_owned())));
    }

    #[tokio::test]
    async fn set_permissions_writes_the_set_when_the_caller_covers_both() {
        let bus = InProcessBus::new();
        let _accounts = accounts(&bus, Some("command.give")).await;
        let mut writes = permission_writes(&bus).await;
        let _audits = answered_audits(&bus).await;
        let change = SetPermissionsReq {
            account_id: 7,
            permissions: "command.tp, command.give".to_owned(),
            ..SetPermissionsReq::default()
        };

        let changed = router(&bus)
            .set_permissions(&token(), &set("command.*"), change)
            .await;

        assert_eq!(changed.unwrap().permissions, "command.give,command.tp");
        let write = writes.recv().await.unwrap();
        assert_eq!(
            (write.account_id, write.permissions.as_str()),
            (7, "command.give,command.tp")
        );
    }

    #[tokio::test]
    async fn set_permissions_is_refused_when_the_caller_does_not_cover_the_new_set() {
        let bus = InProcessBus::new();
        let _accounts = accounts(&bus, Some("")).await;
        let mut writes = permission_writes(&bus).await;
        let _audits = answered_audits(&bus).await;
        let change = SetPermissionsReq {
            account_id: 7,
            permissions: "command.*".to_owned(),
            ..SetPermissionsReq::default()
        };

        let changed = router(&bus)
            .set_permissions(&token(), &set("command.give"), change)
            .await;

        assert_eq!(
            changed,
            Err(AdminError::PermissionDenied("command.*".to_owned()))
        );
        assert!(writes.try_recv().is_err());
    }

    #[tokio::test]
    async fn set_permissions_is_refused_when_the_caller_does_not_cover_the_current_set() {
        let bus = InProcessBus::new();
        let _accounts = accounts(&bus, Some("*")).await;
        let mut writes = permission_writes(&bus).await;
        let _audits = answered_audits(&bus).await;
        let change = SetPermissionsReq {
            account_id: 7,
            ..SetPermissionsReq::default()
        };

        let changed = router(&bus)
            .set_permissions(&token(), &set("command.*"), change)
            .await;

        assert_eq!(changed, Err(AdminError::PermissionDenied("*".to_owned())));
        assert!(writes.try_recv().is_err());
    }

    #[tokio::test]
    async fn set_permissions_of_an_unknown_account_is_not_found() {
        let bus = InProcessBus::new();
        let _accounts = accounts(&bus, None).await;
        let _audits = answered_audits(&bus).await;
        let change = SetPermissionsReq {
            account_id: 7,
            ..SetPermissionsReq::default()
        };

        let changed = router(&bus)
            .set_permissions(&token(), &set("*"), change)
            .await;

        assert_eq!(changed, Err(AdminError::NotFound("account 7".to_owned())));
    }

    #[tokio::test]
    async fn get_account_reads_sdk_and_an_unknown_one_is_not_found() {
        let bus = InProcessBus::new();
        let mut gets = accounts(&bus, Some("command.give")).await;
        let _audits = answered_audits(&bus).await;
        let by_name = GetAccountReq {
            key: Some(get_account_req::Key::Username("alice".to_owned())),
            ..GetAccountReq::default()
        };

        let found = router(&bus).get_account(&token(), by_name.clone()).await;

        assert_eq!(found.unwrap().account_id, 7);
        assert_eq!(gets.recv().await.unwrap(), by_name);

        let bus = InProcessBus::new();
        let _gets = accounts(&bus, None).await;
        let _audits = answered_audits(&bus).await;
        let missing = router(&bus).get_account(&token(), by_name).await;
        assert_eq!(
            missing,
            Err(AdminError::NotFound("account alice".to_owned()))
        );
    }

    #[tokio::test]
    async fn find_players_asks_the_named_regions_dbgate() {
        let bus = InProcessBus::new();
        let answer = |_: &FindPlayerReq| FindPlayerRsp {
            players: vec![PlayerRowSummary {
                uid: UID.0,
                nickname: "Traveler".to_owned(),
                ..PlayerRowSummary::default()
            }],
            ..FindPlayerRsp::default()
        };
        let dbgate = broker_in(&bus, "east", ServiceKind::Dbgate, 1);
        let mut finds = fake(dbgate, |dbgate| dbgate.route(&dbgate::PLAYER_FIND), answer).await;
        let _audits = answered_audits(&bus).await;
        let by_nickname = FindPlayerReq {
            by: Some(find_player_req::By::Nickname("Trav".to_owned())),
            limit: 5,
            ..FindPlayerReq::default()
        };

        let east = Some(Region::new("east").unwrap());
        let found = router(&bus)
            .find_players(&token(), east, by_nickname.clone())
            .await;

        assert_eq!(found.unwrap()[0].nickname, "Traveler");
        assert_eq!(finds.recv().await.unwrap(), by_nickname);
    }

    #[tokio::test]
    async fn player_status_returns_each_location() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::SAVE_WAIT, 2)]).await;
        let _audits = answered_audits(&bus).await;

        let status = router(&bus).player_status(&token(), None, vec![UID]).await;

        assert_eq!(
            status.unwrap(),
            located(PlayerPresence::SAVE_WAIT, 2).players
        );
    }

    #[tokio::test]
    async fn player_status_without_uids_is_a_bad_argument() {
        let bus = InProcessBus::new();
        let _audits = answered_audits(&bus).await;

        let status = router(&bus).player_status(&token(), None, Vec::new()).await;

        assert!(
            matches!(status, Err(AdminError::BadArgument(_))),
            "{status:?}"
        );
    }

    #[tokio::test]
    async fn list_servers_passes_the_kind() {
        let bus = InProcessBus::new();
        let mut lists = multi_servers(&bus, 1).await;
        let _audits = answered_audits(&bus).await;
        let multi = u32::from(ServiceKind::Multi as u8);

        let servers = router(&bus).list_servers(&token(), None, multi).await;

        assert_eq!(servers.unwrap().len(), 1);
        assert_eq!(lists.recv().await.unwrap().kind, multi);
    }

    #[tokio::test]
    async fn every_op_appends_one_audit_row_with_its_outcome() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let mut audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.run(teleport()).await });
        let append = audits.next().await.unwrap();
        let entry = append.message.entry.clone().unwrap();
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        assert!(run.await.unwrap().is_err());
        assert_eq!(entry.caller, "console 1");
        assert_eq!(entry.op, "teleport");
        assert_eq!(entry.region, "dev");
        assert_eq!(entry.target_uid, UID.0);
        assert_eq!(entry.outcome, "player 100000001 is offline");
        assert!(entry.at_ms > 0);
    }

    #[tokio::test]
    async fn an_account_call_is_audited_with_its_account_and_never_the_password() {
        let bus = InProcessBus::new();
        let mut audits = audits(&bus).await;
        let router = router(&bus);
        let create = CreateAccountReq {
            username: "alice".to_owned(),
            password: "hunter22".to_owned(),
            permissions: "admin.*".to_owned(),
            ..CreateAccountReq::default()
        };

        let held = set("command.*");
        let run = tokio::spawn(async move { router.create_account(&token(), &held, create).await });
        let append = audits.next().await.unwrap();
        let entry = append.message.entry.clone().unwrap();
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        assert!(run.await.unwrap().is_err());
        assert_eq!(entry.caller, "token ops");
        assert_eq!(entry.op, "create_account alice");
        assert_eq!(entry.outcome, "no permission: admin.*");
        assert!(!format!("{entry:?}").contains("hunter22"));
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
