use open_shen_admin_api::v1;
use open_shen_admin_api::v1::admin_service_server::AdminService;
use open_shen_transport::admin::{
    AdminError, AdminNode, AdminRequest, AdminRouter, Caller, op_name, required_nodes,
};
use open_shen_transport::proto::{AuditEntry, RunCommandReq};
use open_shen_transport::{Region, Scope};
use open_shen_types::{PermissionNode, Uid, UnixMillis};
use tonic::{Request, Response, Status};

use crate::auth::TokenCaller;
use crate::convert;
use crate::status::status;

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

    /// The token's caller; a miss of any node is audited and refused naming that node.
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

        Err(Status::permission_denied(format!(
            "missing {}",
            missing.as_str()
        )))
    }
}

/// The interceptor put it there; a request without one never got past it.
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

fn account_reply(
    account: Result<open_shen_transport::proto::AccountInfo, AdminError>,
) -> Result<Response<v1::AccountReply>, Status> {
    let account = account.map_err(bad)?;
    let reply = v1::AccountReply {
        account: Some(convert::account(account)),
    };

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
            .set_permissions(&call.caller, &call.token.permissions, change)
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
        let reply = v1::FindPlayersReply {
            players: players.collect(),
        };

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
        let reply = v1::PlayerStatusReply {
            players: players.collect(),
        };

        Ok(Response::new(reply))
    }

    async fn run_op(
        &self,
        request: Request<v1::RunOpRequest>,
    ) -> Result<Response<v1::OpReply>, Status> {
        let region = convert::region(&request.get_ref().region).map_err(bad)?;
        let op = convert::run_op(request.get_ref()).map_err(bad)?;
        let target = target(request.get_ref().target_uid);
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
            server: None,
            op,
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
        let reply = v1::ListServersReply {
            servers: servers.collect(),
        };

        Ok(Response::new(reply))
    }
}
