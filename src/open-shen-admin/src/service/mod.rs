mod convert;
mod plugins;
mod status;
mod tree;

use open_shen_admin_api::v1;
use open_shen_admin_api::v1::admin_service_server::AdminService;
use open_shen_commands::parse::command_name;
use open_shen_commands::render::message;
use open_shen_i18n::Locale;
use open_shen_transport::admin::{
    AdminError, AdminNode, AdminOutcome, AdminRequest, AdminRouter, Caller, CallerInfo, ProtoOp,
    StandingChange, SuggestCommandReq, op_name, required_nodes,
};
use open_shen_transport::proto::{AuditEntry, PluginAdminOp, RevokeGlobalMailReq, RunCommandReq};
use open_shen_transport::{Region, Scope, ServerId};
use open_shen_types::{AccountId, PermissionNode, PermissionSet, Uid, UnixMillis};
use tonic::{Request, Response, Status};

use crate::auth::{OperatorCaller, TokenCaller, bad_token};
use status::status;

/// The gRPC methods: the token's check, then the router call that does the work.
pub struct Admin {
    router: AdminRouter,
    scope: Scope,
    locale: Locale,
}

/// What a method needs from its request before the router runs.
struct Call {
    token: TokenCaller,
    caller: Caller,
    /// Signs the account calls with the CLI's operator token, when it sent one.
    router: AdminRouter,
}

impl Admin {
    /// Its own refusals and command summaries are written in `locale`.
    pub fn new(router: AdminRouter, scope: Scope, locale: Locale) -> Self {
        Self { router, scope, locale }
    }

    /// Checks the token holds every node and returns its caller.
    ///
    /// A miss is audited and refused, naming that node.
    async fn check<T>(
        &self,
        request: &Request<T>,
        op: &str,
        region: Option<&Region>,
        target: Option<Uid>,
        nodes: &[PermissionNode],
    ) -> Result<Call, Status> {
        let token = token(request, self.locale)?;
        let caller = Caller::Token(token.name.clone());
        let Some(missing) = nodes.iter().find(|node| !token.permissions.allows(node)) else {
            let router = match request.extensions().get::<OperatorCaller>() {
                Some(OperatorCaller(key)) => self.router.signed_by(key.clone()),
                None => self.router.clone(),
            };
            return Ok(Call { token, caller, router });
        };

        Err(self
            .refuse_permission(&caller, op, region, target, missing.as_str())
            .await)
    }

    async fn refuse_permission(
        &self,
        caller: &Caller,
        op: &str,
        region: Option<&Region>,
        target: Option<Uid>,
        missing: &str,
    ) -> Status {
        let refused = AdminError::PermissionDenied(missing.to_owned());
        self.audit_refusal(caller, op, region, target, &refused, None)
            .await;

        let args = [("node", missing.into())];

        Status::permission_denied(self.locale.format("admin-server-permission-denied", &args))
    }

    /// The row of a call refused before the router ran, which would have written it.
    ///
    /// `line` is a command line as typed, which the row then carries.
    async fn audit_refusal(
        &self,
        caller: &Caller,
        op: &str,
        region: Option<&Region>,
        target: Option<Uid>,
        refused: &AdminError,
        line: Option<&str>,
    ) {
        let region = region.map_or(self.scope.as_str(), Region::as_str);
        let entry = AuditEntry {
            at_ms: UnixMillis::now().0,
            caller: caller.to_string(),
            op: op.to_owned(),
            region: region.to_owned(),
            target_uid: target.map_or(0, |uid| uid.0),
            outcome: refused.to_string(),
            line: line.unwrap_or_default().to_owned(),
            ..AuditEntry::default()
        };
        self.router.audit(entry).await;
    }

    /// Refuses, and audits, a line no game would parse, before it is routed.
    ///
    /// Without node's table the line fails here, as the router would fail asking node too.
    async fn check_line(
        &self,
        caller: &Caller,
        region: Option<&Region>,
        target: Option<Uid>,
        held: &PermissionSet,
        line: &str,
    ) -> Result<(), Status> {
        let refused = match self.router.commands(region.cloned()).await {
            Ok(rows) => {
                let registry = tree::node_registry(tree::agreed(&rows));
                match tree::check_line(&registry, line, target, held, self.locale) {
                    Ok(()) => return Ok(()),
                    Err(reply) => AdminError::BadArgument(message(&reply)),
                }
            }
            Err(error) => error,
        };

        let name = command_name(line).unwrap_or_default();
        let op = format!("run {name}");
        self.audit_refusal(caller, &op, region, target, &refused, Some(line))
            .await;

        Err(bad(refused, self.locale))
    }

    async fn account_standing(
        &self,
        request: Request<v1::AccountIdRequest>,
        change: StandingChange,
    ) -> Result<Response<v1::AccountReply>, Status> {
        let node = AdminNode::account_standing(change).node();
        let op = standing_op(change, "account");
        let call = self.check(&request, &op, None, None, &[node]).await?;
        let account = AccountId(request.get_ref().account_id);
        let changed = call
            .router
            .account_standing(&call.caller, change, account)
            .await;

        account_reply(changed, self.locale)
    }

    async fn uid_standing(
        &self,
        request: Request<v1::PlayerIdRequest>,
        change: StandingChange,
    ) -> Result<Response<v1::PlayerStandingReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let uid = request.get_ref().uid;
        let node = AdminNode::uid_standing(change).node();
        let op = standing_op(change, "player");
        let call = self
            .check(&request, &op, region.as_ref(), target(uid), &[node])
            .await?;
        let changed = self
            .router
            .uid_standing(&call.caller, region, change, Uid(uid))
            .await;

        let standing =
            convert::player_standing(uid, changed.map_err(|error| bad(error, self.locale))?);

        Ok(Response::new(standing))
    }

    /// Checks the node of a dead-letter call.
    ///
    /// Returns the caller, region, uid and seq.
    async fn dead_op(
        &self,
        request: &Request<v1::DeadOpRequest>,
        op: &str,
        node: AdminNode,
    ) -> Result<(Call, Option<Region>, Uid, u64), Status> {
        let dead = request.get_ref();
        let region =
            convert::region(&dead.region, self.locale).map_err(|error| bad(error, self.locale))?;
        let uid = Uid(dead.uid);
        let call = self
            .check(request, op, region.as_ref(), Some(uid), &[node.node()])
            .await?;

        Ok((call, region, uid, dead.seq))
    }

    async fn proto_op<T>(
        &self,
        request: &Request<T>,
        region: Option<Region>,
        op: ProtoOp,
    ) -> Result<Response<v1::OpReply>, Status> {
        let node = AdminNode::proto(&op).node();
        let call = self
            .check(request, "proto_op", region.as_ref(), None, &[node])
            .await?;
        let ran = self.router.proto_op(&call.caller, region, op, None).await;

        Ok(Response::new(op_reply(
            ran.map_err(|error| bad(error, self.locale))?,
        )))
    }

    /// `""` is the admin server's own region, which a scope always names here.
    fn region_or_own(&self, name: &str) -> Result<Region, Status> {
        if let Some(region) =
            convert::region(name, self.locale).map_err(|error| bad(error, self.locale))?
        {
            return Ok(region);
        }

        match &self.scope {
            Scope::Region(region) => Ok(region.clone()),
            Scope::Global => Err(Status::invalid_argument(
                self.locale.text("admin-server-region-needed"),
            )),
        }
    }
}

/// The interceptor put it there.
///
/// A request without one never got past it.
fn token<T>(request: &Request<T>, locale: Locale) -> Result<TokenCaller, Status> {
    let token = request.extensions().get::<TokenCaller>().cloned();

    token.ok_or_else(|| bad_token(locale))
}

fn bad(error: AdminError, locale: Locale) -> Status {
    status(&error, locale)
}

fn target(uid: u32) -> Option<Uid> {
    (uid != 0).then_some(Uid(uid))
}

fn empty(done: Result<(), AdminError>, locale: Locale) -> Result<Response<v1::Empty>, Status> {
    done.map_err(|error| bad(error, locale))?;

    Ok(Response::new(v1::Empty {}))
}

/// The audit name of a refused standing call, as the router names the ones it runs.
fn standing_op(change: StandingChange, on: &str) -> String {
    let verb = match change {
        StandingChange::Unban => "unban",
        StandingChange::Delete => "delete",
        StandingChange::Reactivate => "reactivate",
    };
    format!("{verb}_{on}")
}

fn op_reply(outcome: AdminOutcome) -> v1::OpReply {
    v1::OpReply {
        output: outcome.lines,
        styled: outcome.styled.iter().map(convert::styled_line).collect(),
        status: convert::command_status(outcome.status).into(),
    }
}

fn account_reply(
    account: Result<open_shen_transport::proto::AccountInfo, AdminError>,
    locale: Locale,
) -> Result<Response<v1::AccountReply>, Status> {
    let account = account.map_err(|error| bad(error, locale))?;
    let reply = v1::AccountReply { account: Some(convert::account(account)) };

    Ok(Response::new(reply))
}

#[tonic::async_trait]
impl AdminService for Admin {
    async fn create_account(
        &self,
        request: Request<v1::CreateAccountRequest>,
    ) -> Result<Response<v1::AccountReply>, Status> {
        let node = AdminNode::AccountCreate.node();
        let call = self
            .check(&request, "create_account", None, None, &[node])
            .await?;
        let create = convert::create_account(request.into_inner());
        let created = call
            .router
            .create_account(&call.caller, &call.token.permissions, create)
            .await;

        account_reply(created, self.locale)
    }

    async fn set_permissions(
        &self,
        request: Request<v1::SetPermissionsRequest>,
    ) -> Result<Response<v1::AccountReply>, Status> {
        let node = AdminNode::AccountPermissions.node();
        let call = self
            .check(&request, "set_permissions", None, None, &[node])
            .await?;
        let change = convert::set_permissions(request.into_inner());
        let changed = call
            .router
            .set_permissions(&call.caller, &call.token.permissions, change, None)
            .await;

        account_reply(changed, self.locale)
    }

    async fn get_account(
        &self,
        request: Request<v1::GetAccountRequest>,
    ) -> Result<Response<v1::AccountReply>, Status> {
        let node = AdminNode::AccountRead.node();
        let call = self
            .check(&request, "get_account", None, None, &[node])
            .await?;
        let get = convert::get_account(request.into_inner());
        let found = self.router.get_account(&call.caller, get).await;

        account_reply(found, self.locale)
    }

    async fn find_players(
        &self,
        request: Request<v1::FindPlayersRequest>,
    ) -> Result<Response<v1::FindPlayersReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::PlayerFind.node();
        let call = self
            .check(&request, "find_players", region.as_ref(), None, &[node])
            .await?;
        let find = convert::find_players(request.get_ref());
        let found = self.router.find_players(&call.caller, region, find).await;

        let players = found
            .map_err(|error| bad(error, self.locale))?
            .into_iter()
            .map(convert::player_row);
        let reply = v1::FindPlayersReply { players: players.collect() };

        Ok(Response::new(reply))
    }

    async fn get_player_status(
        &self,
        request: Request<v1::PlayerStatusRequest>,
    ) -> Result<Response<v1::PlayerStatusReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::PlayerStatus.node();
        let call = self
            .check(&request, "player_status", region.as_ref(), None, &[node])
            .await?;
        let uids = request.get_ref().uids.iter().map(|&uid| Uid(uid)).collect();
        let located = self.router.player_status(&call.caller, region, uids).await;

        let players = located
            .map_err(|error| bad(error, self.locale))?
            .into_iter()
            .map(convert::presence);
        let reply = v1::PlayerStatusReply { players: players.collect() };

        Ok(Response::new(reply))
    }

    async fn run_op(
        &self,
        request: Request<v1::RunOpRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let op = convert::run_op(request.get_ref(), self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let target = target(request.get_ref().target_uid);
        let server = ServerId::new(request.get_ref().server_id);
        let internal = op.op.as_ref().expect("convert::run_op always sets the op");
        let caller = Caller::Token(token(&request, self.locale)?.name);
        let nodes = required_nodes(&caller, internal, target);
        let name = op_name(Some(internal));
        let call = self
            .check(&request, name, region.as_ref(), target, &nodes)
            .await?;
        let run = AdminRequest {
            caller: call.caller,
            region,
            target,
            server,
            op,
            line: None,
            language: Some(self.locale.tag().to_owned()),
            grants: Some(call.token.permissions.clone()),
        };
        let ran = self
            .router
            .run(run)
            .await
            .map_err(|error| bad(error, self.locale))?;

        Ok(Response::new(op_reply(ran)))
    }

    async fn run_command(
        &self,
        request: Request<v1::RunCommandRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let target_uid = request.get_ref().target_uid;
        let node = AdminNode::Run.node();
        let call = self
            .check(
                &request,
                "run",
                region.as_ref(),
                target(target_uid),
                &[node],
            )
            .await?;
        let line = request.into_inner().line;
        let held = &call.token.permissions;
        self.check_line(
            &call.caller,
            region.as_ref(),
            target(target_uid),
            held,
            &line,
        )
        .await?;

        let language = CallerInfo {
            language: self.locale.tag().to_owned(),
            ..CallerInfo::default()
        };
        let run = RunCommandReq {
            caller: Some(language),
            permissions: call.token.permissions.to_db_string(),
            target_uid,
            line,
            ..RunCommandReq::default()
        };
        let ran = self.router.run_command(&call.caller, region, run).await;

        Ok(Response::new(op_reply(
            ran.map_err(|error| bad(error, self.locale))?,
        )))
    }

    async fn list_commands(
        &self,
        request: Request<v1::ListCommandsRequest>,
    ) -> Result<Response<v1::ListCommandsReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::Run.node();
        let call = self
            .check(&request, "list_commands", region.as_ref(), None, &[node])
            .await?;
        let rows = self
            .router
            .commands(region)
            .await
            .map_err(|error| bad(error, self.locale))?;

        let registry = tree::node_registry(tree::every(&rows));
        let commands = tree::listed(&registry, &call.token.permissions, self.locale);

        Ok(Response::new(v1::ListCommandsReply { commands }))
    }

    async fn suggest_command(
        &self,
        request: Request<v1::SuggestCommandRequest>,
    ) -> Result<Response<v1::SuggestCommandReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::Run.node();
        let call = self
            .check(&request, "suggest_command", region.as_ref(), None, &[node])
            .await?;
        let request = request.into_inner();
        let suggest = SuggestCommandReq {
            permissions: call.token.permissions.to_db_string(),
            target_uid: request.target_uid,
            line: request.line,
            cursor: request.cursor,
            ..SuggestCommandReq::default()
        };
        let suggested = self.router.suggest(&call.caller, region, suggest).await;

        Ok(Response::new(convert::suggestions(
            suggested.map_err(|error| bad(error, self.locale))?,
        )))
    }

    async fn list_servers(
        &self,
        request: Request<v1::ListServersRequest>,
    ) -> Result<Response<v1::ListServersReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let kind = convert::server_kind(&request.get_ref().kind, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::ServerList.node();
        let call = self
            .check(&request, "list_servers", region.as_ref(), None, &[node])
            .await?;
        let listed = self.router.list_servers(&call.caller, region, kind).await;

        let servers = listed
            .map_err(|error| bad(error, self.locale))?
            .into_iter()
            .map(convert::server);
        let reply = v1::ListServersReply { servers: servers.collect() };

        Ok(Response::new(reply))
    }

    async fn export_player(
        &self,
        request: Request<v1::ExportPlayerRequest>,
    ) -> Result<Response<v1::PlayerExport>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let uid = Uid(request.get_ref().uid);
        let node = AdminNode::PlayerExport.node();
        let call = self
            .check(
                &request,
                "export_player",
                region.as_ref(),
                Some(uid),
                &[node],
            )
            .await?;
        let exported = self.router.export_player(&call.caller, region, uid).await;

        let export = convert::player_export(
            exported.map_err(|error| bad(error, self.locale))?,
            UnixMillis::now().0,
        );

        Ok(Response::new(export))
    }

    async fn import_player(
        &self,
        request: Request<v1::ImportPlayerRequest>,
    ) -> Result<Response<v1::ImportPlayerReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let uid = Uid(request.get_ref().uid);
        let node = AdminNode::PlayerImport.node();
        let call = self
            .check(
                &request,
                "import_player",
                region.as_ref(),
                Some(uid),
                &[node],
            )
            .await?;
        let request = request.into_inner();
        let export = request.export.unwrap_or_default();
        let player = match convert::exported_player(export, self.locale) {
            Ok(player) => player,
            Err(refused) => {
                let region = region.as_ref();
                self.audit_refusal(
                    &call.caller,
                    "import_player",
                    region,
                    Some(uid),
                    &refused,
                    None,
                )
                .await;
                return Err(bad(refused, self.locale));
            }
        };
        let imported = self
            .router
            .import_player(
                &call.caller,
                region,
                uid,
                player,
                request.expected_data_version,
            )
            .await;

        let data_version = imported.map_err(|error| bad(error, self.locale))?;

        Ok(Response::new(v1::ImportPlayerReply { data_version }))
    }

    async fn ban_account(
        &self,
        request: Request<v1::BanAccountRequest>,
    ) -> Result<Response<v1::AccountReply>, Status> {
        let node = AdminNode::AccountBan.node();
        let call = self
            .check(&request, "ban_account", None, None, &[node])
            .await?;
        let ban = convert::ban_account(request.into_inner());
        let banned = call.router.ban_account(&call.caller, ban).await;

        account_reply(banned, self.locale)
    }

    async fn unban_account(
        &self,
        request: Request<v1::AccountIdRequest>,
    ) -> Result<Response<v1::AccountReply>, Status> {
        self.account_standing(request, StandingChange::Unban).await
    }

    async fn delete_account(
        &self,
        request: Request<v1::AccountIdRequest>,
    ) -> Result<Response<v1::AccountReply>, Status> {
        self.account_standing(request, StandingChange::Delete).await
    }

    async fn reactivate_account(
        &self,
        request: Request<v1::AccountIdRequest>,
    ) -> Result<Response<v1::AccountReply>, Status> {
        self.account_standing(request, StandingChange::Reactivate)
            .await
    }

    async fn ban_player(
        &self,
        request: Request<v1::BanPlayerRequest>,
    ) -> Result<Response<v1::PlayerStandingReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let uid = request.get_ref().uid;
        let node = AdminNode::PlayerBan.node();
        let call = self
            .check(
                &request,
                "ban_player",
                region.as_ref(),
                target(uid),
                &[node],
            )
            .await?;
        let ban = convert::ban_player(request.get_ref());
        let banned = self.router.ban_uid(&call.caller, region, ban).await;

        let standing =
            convert::player_standing(uid, banned.map_err(|error| bad(error, self.locale))?);

        Ok(Response::new(standing))
    }

    async fn unban_player(
        &self,
        request: Request<v1::PlayerIdRequest>,
    ) -> Result<Response<v1::PlayerStandingReply>, Status> {
        self.uid_standing(request, StandingChange::Unban).await
    }

    async fn delete_player(
        &self,
        request: Request<v1::PlayerIdRequest>,
    ) -> Result<Response<v1::PlayerStandingReply>, Status> {
        self.uid_standing(request, StandingChange::Delete).await
    }

    async fn reactivate_player(
        &self,
        request: Request<v1::PlayerIdRequest>,
    ) -> Result<Response<v1::PlayerStandingReply>, Status> {
        self.uid_standing(request, StandingChange::Reactivate).await
    }

    async fn send_global_mail(
        &self,
        request: Request<v1::SendGlobalMailRequest>,
    ) -> Result<Response<v1::GlobalMailReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::MailGlobal.node();
        let call = self
            .check(&request, "send_global_mail", region.as_ref(), None, &[node])
            .await?;
        let mail = convert::global_mail(request.get_ref());
        let sent = self
            .router
            .send_global_mail(&call.caller, region, mail)
            .await;

        let id = sent.map_err(|error| bad(error, self.locale))?;

        Ok(Response::new(v1::GlobalMailReply { id }))
    }

    async fn revoke_global_mail(
        &self,
        request: Request<v1::RevokeGlobalMailRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::MailGlobal.node();
        let call = self
            .check(
                &request,
                "revoke_global_mail",
                region.as_ref(),
                None,
                &[node],
            )
            .await?;
        let revoke = RevokeGlobalMailReq {
            id: request.get_ref().id,
            ..RevokeGlobalMailReq::default()
        };
        let revoked = self
            .router
            .revoke_global_mail(&call.caller, region, revoke)
            .await;

        empty(revoked, self.locale)
    }

    async fn set_calendar_entries(
        &self,
        request: Request<v1::SetCalendarEntriesRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::ActivityCalendar.node();
        let call = self
            .check(
                &request,
                "set_calendar_entries",
                region.as_ref(),
                None,
                &[node],
            )
            .await?;
        let set = convert::calendar_entries(request.get_ref());
        let done = self
            .router
            .set_calendar_entries(&call.caller, region, set)
            .await;

        empty(done, self.locale)
    }

    async fn remove_calendar_entries(
        &self,
        request: Request<v1::RemoveCalendarEntriesRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let node = AdminNode::ActivityCalendar.node();
        let op = "remove_calendar_entries";
        let call = self
            .check(&request, op, region.as_ref(), None, &[node])
            .await?;
        let remove = convert::calendar_keys(request.get_ref());
        let done = self
            .router
            .remove_calendar_entries(&call.caller, region, remove)
            .await;

        empty(done, self.locale)
    }

    async fn list_dead_ops(
        &self,
        request: Request<v1::ListDeadOpsRequest>,
    ) -> Result<Response<v1::ListDeadOpsReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let uid = target(request.get_ref().uid);
        let node = AdminNode::OfflineOpRead.node();
        let call = self
            .check(&request, "list_dead_ops", region.as_ref(), uid, &[node])
            .await?;
        let list = convert::list_dead_ops(request.get_ref());
        let listed = self.router.list_dead_ops(&call.caller, region, list).await;

        let ops = listed
            .map_err(|error| bad(error, self.locale))?
            .into_iter()
            .map(convert::dead_op);

        Ok(Response::new(v1::ListDeadOpsReply { ops: ops.collect() }))
    }

    async fn show_dead_op(
        &self,
        request: Request<v1::DeadOpRequest>,
    ) -> Result<Response<v1::DeadOpJson>, Status> {
        let (call, region, uid, seq) = self
            .dead_op(&request, "show_dead_op", AdminNode::OfflineOpRead)
            .await?;
        let shown = self
            .router
            .show_dead_op(&call.caller, region, uid, seq)
            .await;

        let json = shown.map_err(|error| bad(error, self.locale))?;

        Ok(Response::new(v1::DeadOpJson { json }))
    }

    async fn replay_dead_op(
        &self,
        request: Request<v1::DeadOpRequest>,
    ) -> Result<Response<v1::ReplayDeadOpReply>, Status> {
        let (call, region, uid, seq) = self
            .dead_op(&request, "replay_dead_op", AdminNode::OfflineOpReplay)
            .await?;
        let replayed = self
            .router
            .replay_dead_op(&call.caller, region, uid, seq)
            .await;

        let (seq, duplicate) = replayed.map_err(|error| bad(error, self.locale))?;

        Ok(Response::new(v1::ReplayDeadOpReply { seq, duplicate }))
    }

    async fn discard_dead_op(
        &self,
        request: Request<v1::DeadOpRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let (call, region, uid, seq) = self
            .dead_op(&request, "discard_dead_op", AdminNode::OfflineOpDiscard)
            .await?;
        let discarded = self
            .router
            .discard_dead_op(&call.caller, region, uid, seq)
            .await;

        empty(discarded, self.locale)
    }

    async fn remap_proto(
        &self,
        request: Request<v1::RemapProtoRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let op = convert::remap(request.get_ref());

        self.proto_op(&request, region, op).await
    }

    async fn clear_proto_remaps(
        &self,
        request: Request<v1::ProtoVersionRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let op = convert::clear_remaps(request.get_ref());

        self.proto_op(&request, region, op).await
    }

    async fn load_proto_schema(
        &self,
        request: Request<v1::LoadProtoSchemaRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let op = convert::load_schema(request.get_ref());

        self.proto_op(&request, region, op).await
    }

    async fn replace_permissions(
        &self,
        request: Request<v1::ReplacePermissionsRequest>,
    ) -> Result<Response<v1::ReplacePermissionsReply>, Status> {
        let node = AdminNode::AccountPermissions.node();
        let call = self
            .check(&request, "replace_permissions", None, None, &[node])
            .await?;
        let replace = convert::replace_permissions(request.into_inner());
        let replaced = call
            .router
            .replace_permissions(&call.caller, &call.token.permissions, replace, None)
            .await;

        let changed = replaced.map_err(|error| bad(error, self.locale))?;

        Ok(Response::new(v1::ReplacePermissionsReply { changed }))
    }

    async fn set_maintenance(
        &self,
        request: Request<v1::SetMaintenanceRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = self.region_or_own(&request.get_ref().region)?;
        let node = AdminNode::RegionMaintenance.node();
        let call = self
            .check(&request, "set_maintenance", Some(&region), None, &[node])
            .await?;
        let window = match convert::maintenance_window(request.get_ref(), self.locale) {
            Ok(window) => window,
            Err(refused) => {
                let region = Some(&region);
                self.audit_refusal(
                    &call.caller,
                    "set_maintenance",
                    region,
                    None,
                    &refused,
                    None,
                )
                .await;
                return Err(bad(refused, self.locale));
            }
        };
        let set = call
            .router
            .set_maintenance(&call.caller, region, Some(window))
            .await;

        empty(set, self.locale)
    }

    async fn clear_maintenance(
        &self,
        request: Request<v1::RegionRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = self.region_or_own(&request.get_ref().region)?;
        let node = AdminNode::RegionMaintenance.node();
        let call = self
            .check(&request, "clear_maintenance", Some(&region), None, &[node])
            .await?;
        let cleared = call
            .router
            .set_maintenance(&call.caller, region, None)
            .await;

        empty(cleared, self.locale)
    }

    async fn list_audit(
        &self,
        request: Request<v1::ListAuditRequest>,
    ) -> Result<Response<v1::ListAuditReply>, Status> {
        let uid = target(request.get_ref().target_uid);
        let node = AdminNode::AuditRead.node();
        let call = self
            .check(&request, "list_audit", None, uid, &[node])
            .await?;
        let filter = convert::list_audit(request.into_inner());
        let listed = self.router.list_audit(&call.caller, filter).await;

        let rows = listed
            .map_err(|error| bad(error, self.locale))?
            .into_iter()
            .map(convert::audit_row);

        Ok(Response::new(v1::ListAuditReply { rows: rows.collect() }))
    }

    async fn create_api_key(
        &self,
        request: Request<v1::CreateApiKeyRequest>,
    ) -> Result<Response<v1::CreateApiKeyReply>, Status> {
        let name = &request.get_ref().name;
        let op = format!("create_api_key {name}");
        let node = AdminNode::ApiKeyCreate.node();
        let call = self.check(&request, &op, None, None, &[node]).await?;
        // A key can reset any account's password, admins' included, so it takes every permission.
        if !call.token.permissions.covers(&PermissionSet::all()) {
            return Err(self
                .refuse_permission(&call.caller, &op, None, None, "*")
                .await);
        }

        let created = call.router.create_api_key(&call.caller, name).await;

        let created = created.map_err(|error| bad(error, self.locale))?;
        let reply = v1::CreateApiKeyReply {
            api_key: created.info.map(convert::api_key),
            key: created.key,
        };

        Ok(Response::new(reply))
    }

    async fn list_api_keys(
        &self,
        request: Request<v1::ListApiKeysRequest>,
    ) -> Result<Response<v1::ListApiKeysReply>, Status> {
        let node = AdminNode::ApiKeyRead.node();
        let call = self
            .check(&request, "list_api_keys", None, None, &[node])
            .await?;
        let listed = call.router.list_api_keys(&call.caller).await;

        let keys = listed
            .map_err(|error| bad(error, self.locale))?
            .into_iter()
            .map(convert::api_key);

        Ok(Response::new(v1::ListApiKeysReply {
            api_keys: keys.collect(),
        }))
    }

    async fn revoke_api_key(
        &self,
        request: Request<v1::RevokeApiKeyRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let name = &request.get_ref().name;
        let op = format!("revoke_api_key {name}");
        let node = AdminNode::ApiKeyRevoke.node();
        let call = self.check(&request, &op, None, None, &[node]).await?;
        let revoked = call.router.revoke_api_key(&call.caller, name).await;

        empty(revoked, self.locale)
    }

    async fn list_plugins(
        &self,
        request: Request<v1::ListPluginsRequest>,
    ) -> Result<Response<v1::PluginsReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let (node, op) = (AdminNode::PluginList, PluginAdminOp::LIST);

        self.plugin_call(&request, region, node, op, "").await
    }

    async fn enable_plugin(
        &self,
        request: Request<v1::PluginRequest>,
    ) -> Result<Response<v1::PluginsReply>, Status> {
        let (node, op) = (AdminNode::PluginEnable, PluginAdminOp::ENABLE);

        self.plugin_request(request, node, op).await
    }

    async fn disable_plugin(
        &self,
        request: Request<v1::PluginRequest>,
    ) -> Result<Response<v1::PluginsReply>, Status> {
        let (node, op) = (AdminNode::PluginDisable, PluginAdminOp::DISABLE);

        self.plugin_request(request, node, op).await
    }

    async fn reload_plugin(
        &self,
        request: Request<v1::PluginRequest>,
    ) -> Result<Response<v1::PluginsReply>, Status> {
        let (node, op) = (AdminNode::PluginReload, PluginAdminOp::RELOAD);

        self.plugin_request(request, node, op).await
    }

    async fn send_plugin_message(
        &self,
        request: Request<v1::SendPluginMessageRequest>,
    ) -> Result<Response<v1::SendPluginMessageReply>, Status> {
        self.plugin_message(request).await
    }
}
