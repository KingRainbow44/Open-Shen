mod convert;
mod status;

use open_shen_admin_api::v1;
use open_shen_admin_api::v1::admin_service_server::AdminService;
use open_shen_transport::admin::{
    AdminError, AdminNode, AdminRequest, AdminRouter, Caller, ProtoOp, StandingChange, op_name,
    required_nodes,
};
use open_shen_transport::proto::{AuditEntry, RevokeGlobalMailReq, RunCommandReq};
use open_shen_transport::{Region, Scope, ServerId};
use open_shen_types::{AccountId, PermissionNode, Uid, UnixMillis};
use tonic::{Request, Response, Status};

use crate::auth::TokenCaller;
use status::status;

/// The gRPC methods: the token's check, then the router call that does the work.
pub struct Admin {
    router: AdminRouter,
    scope: Scope,
}

/// What a method needs from its request before the router runs.
struct Call {
    token: TokenCaller,
    caller: Caller,
}

impl Admin {
    pub fn new(router: AdminRouter, scope: Scope) -> Self {
        Self { router, scope }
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
        let token = token(request)?;
        let caller = Caller::Token(token.name.clone());
        let Some(missing) = nodes.iter().find(|node| !token.permissions.allows(node)) else {
            return Ok(Call { token, caller });
        };

        let refused = AdminError::PermissionDenied(missing.as_str().to_owned());
        self.audit_refusal(&caller, op, region, target, &refused)
            .await;

        Err(Status::permission_denied(format!(
            "missing {}",
            missing.as_str()
        )))
    }

    /// The row of a call refused before the router ran, which would have written it.
    async fn audit_refusal(
        &self,
        caller: &Caller,
        op: &str,
        region: Option<&Region>,
        target: Option<Uid>,
        refused: &AdminError,
    ) {
        let region = region.map_or(self.scope.as_str(), Region::as_str);
        let entry = AuditEntry {
            at_ms: UnixMillis::now().0,
            caller: caller.to_string(),
            op: op.to_owned(),
            region: region.to_owned(),
            target_uid: target.map_or(0, |uid| uid.0),
            outcome: refused.to_string(),
            ..AuditEntry::default()
        };
        self.router.audit(entry).await;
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
        let changed = self
            .router
            .account_standing(&call.caller, change, account)
            .await;

        account_reply(changed)
    }

    async fn uid_standing(
        &self,
        request: Request<v1::PlayerIdRequest>,
        change: StandingChange,
    ) -> Result<Response<v1::PlayerStandingReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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

        let standing = convert::player_standing(uid, changed.map_err(bad)?);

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
        let region = convert::region(&dead.region).map_err(bad)?;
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
        let ran = self.router.proto_op(&call.caller, region, op).await;

        let output = ran.map_err(bad)?.lines;

        Ok(Response::new(v1::OpReply { output }))
    }

    /// `""` is the admin server's own region, which a scope always names here.
    fn region_or_own(&self, name: &str) -> Result<Region, Status> {
        if let Some(region) = convert::region(name).map_err(bad)? {
            return Ok(region);
        }

        match &self.scope {
            Scope::Region(region) => Ok(region.clone()),
            Scope::Global => Err(Status::invalid_argument("name the region")),
        }
    }
}

/// The interceptor put it there.
///
/// A request without one never got past it.
fn token<T>(request: &Request<T>) -> Result<TokenCaller, Status> {
    let token = request.extensions().get::<TokenCaller>().cloned();

    token.ok_or_else(|| Status::unauthenticated("invalid token"))
}

fn bad(error: AdminError) -> Status {
    status(&error)
}

fn target(uid: u32) -> Option<Uid> {
    (uid != 0).then_some(Uid(uid))
}

fn empty(done: Result<(), AdminError>) -> Result<Response<v1::Empty>, Status> {
    done.map_err(bad)?;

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

fn account_reply(
    account: Result<open_shen_transport::proto::AccountInfo, AdminError>,
) -> Result<Response<v1::AccountReply>, Status> {
    let account = account.map_err(bad)?;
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
        let created = self
            .router
            .create_account(&call.caller, &call.token.permissions, create)
            .await;

        account_reply(created)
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
        let changed = self
            .router
            .set_permissions(&call.caller, &call.token.permissions, change, None)
            .await;

        account_reply(changed)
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

        account_reply(found)
    }

    async fn find_players(
        &self,
        request: Request<v1::FindPlayersRequest>,
    ) -> Result<Response<v1::FindPlayersReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let node = AdminNode::PlayerFind.node();
        let call = self
            .check(&request, "find_players", region.as_ref(), None, &[node])
            .await?;
        let find = convert::find_players(request.get_ref());
        let found = self.router.find_players(&call.caller, region, find).await;

        let players = found.map_err(bad)?.into_iter().map(convert::player_row);
        let reply = v1::FindPlayersReply { players: players.collect() };

        Ok(Response::new(reply))
    }

    async fn get_player_status(
        &self,
        request: Request<v1::PlayerStatusRequest>,
    ) -> Result<Response<v1::PlayerStatusReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let node = AdminNode::PlayerStatus.node();
        let call = self
            .check(&request, "player_status", region.as_ref(), None, &[node])
            .await?;
        let uids = request.get_ref().uids.iter().map(|&uid| Uid(uid)).collect();
        let located = self.router.player_status(&call.caller, region, uids).await;

        let players = located.map_err(bad)?.into_iter().map(convert::presence);
        let reply = v1::PlayerStatusReply { players: players.collect() };

        Ok(Response::new(reply))
    }

    async fn run_op(
        &self,
        request: Request<v1::RunOpRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let op = convert::run_op(request.get_ref()).map_err(bad)?;
        let target = target(request.get_ref().target_uid);
        let server = ServerId::new(request.get_ref().server_id);
        let internal = op.op.as_ref().expect("convert::run_op always sets the op");
        let caller = Caller::Token(token(&request)?.name);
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
            language: None,
        };
        let ran = self.router.run(run).await.map_err(bad)?;

        Ok(Response::new(v1::OpReply { output: ran.lines }))
    }

    async fn run_command(
        &self,
        request: Request<v1::RunCommandRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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
        let run = RunCommandReq {
            permissions: call.token.permissions.to_db_string(),
            target_uid,
            line: request.into_inner().line,
            ..RunCommandReq::default()
        };
        let ran = self.router.run_command(&call.caller, region, run).await;

        let output = ran.map_err(bad)?.lines;

        Ok(Response::new(v1::OpReply { output }))
    }

    async fn list_servers(
        &self,
        request: Request<v1::ListServersRequest>,
    ) -> Result<Response<v1::ListServersReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let kind = convert::server_kind(&request.get_ref().kind).map_err(bad)?;
        let node = AdminNode::ServerList.node();
        let call = self
            .check(&request, "list_servers", region.as_ref(), None, &[node])
            .await?;
        let listed = self.router.list_servers(&call.caller, region, kind).await;

        let servers = listed.map_err(bad)?.into_iter().map(convert::server);
        let reply = v1::ListServersReply { servers: servers.collect() };

        Ok(Response::new(reply))
    }

    async fn export_player(
        &self,
        request: Request<v1::ExportPlayerRequest>,
    ) -> Result<Response<v1::PlayerExport>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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

        let export = convert::player_export(exported.map_err(bad)?, UnixMillis::now().0);

        Ok(Response::new(export))
    }

    async fn import_player(
        &self,
        request: Request<v1::ImportPlayerRequest>,
    ) -> Result<Response<v1::ImportPlayerReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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
        let player = match convert::exported_player(export) {
            Ok(player) => player,
            Err(refused) => {
                let region = region.as_ref();
                self.audit_refusal(&call.caller, "import_player", region, Some(uid), &refused)
                    .await;
                return Err(bad(refused));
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

        let data_version = imported.map_err(bad)?;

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
        let banned = self.router.ban_account(&call.caller, ban).await;

        account_reply(banned)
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
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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

        let standing = convert::player_standing(uid, banned.map_err(bad)?);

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
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let node = AdminNode::MailGlobal.node();
        let call = self
            .check(&request, "send_global_mail", region.as_ref(), None, &[node])
            .await?;
        let mail = convert::global_mail(request.get_ref());
        let sent = self
            .router
            .send_global_mail(&call.caller, region, mail)
            .await;

        let id = sent.map_err(bad)?;

        Ok(Response::new(v1::GlobalMailReply { id }))
    }

    async fn revoke_global_mail(
        &self,
        request: Request<v1::RevokeGlobalMailRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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

        empty(revoked)
    }

    async fn set_calendar_entries(
        &self,
        request: Request<v1::SetCalendarEntriesRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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

        empty(done)
    }

    async fn remove_calendar_entries(
        &self,
        request: Request<v1::RemoveCalendarEntriesRequest>,
    ) -> Result<Response<v1::Empty>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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

        empty(done)
    }

    async fn list_dead_ops(
        &self,
        request: Request<v1::ListDeadOpsRequest>,
    ) -> Result<Response<v1::ListDeadOpsReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let uid = target(request.get_ref().uid);
        let node = AdminNode::OfflineOpRead.node();
        let call = self
            .check(&request, "list_dead_ops", region.as_ref(), uid, &[node])
            .await?;
        let list = convert::list_dead_ops(request.get_ref());
        let listed = self.router.list_dead_ops(&call.caller, region, list).await;

        let ops = listed.map_err(bad)?.into_iter().map(convert::dead_op);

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

        let json = shown.map_err(bad)?;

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

        let (seq, duplicate) = replayed.map_err(bad)?;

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

        empty(discarded)
    }

    async fn remap_proto(
        &self,
        request: Request<v1::RemapProtoRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let op = convert::remap(request.get_ref());

        self.proto_op(&request, region, op).await
    }

    async fn clear_proto_remaps(
        &self,
        request: Request<v1::ProtoVersionRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let op = convert::clear_remaps(request.get_ref());

        self.proto_op(&request, region, op).await
    }

    async fn load_proto_schema(
        &self,
        request: Request<v1::LoadProtoSchemaRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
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
        let replaced = self
            .router
            .replace_permissions(&call.caller, &call.token.permissions, replace, None)
            .await;

        let changed = replaced.map_err(bad)?;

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
        let window = match convert::maintenance_window(request.get_ref()) {
            Ok(window) => window,
            Err(refused) => {
                let region = Some(&region);
                self.audit_refusal(&call.caller, "set_maintenance", region, None, &refused)
                    .await;
                return Err(bad(refused));
            }
        };
        let set = self
            .router
            .set_maintenance(&call.caller, region, Some(window))
            .await;

        empty(set)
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
        let cleared = self
            .router
            .set_maintenance(&call.caller, region, None)
            .await;

        empty(cleared)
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

        let rows = listed.map_err(bad)?.into_iter().map(convert::audit_row);

        Ok(Response::new(v1::ListAuditReply { rows: rows.collect() }))
    }
}
