use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use open_shen_commands::text::thousands;
use open_shen_commands::{Reply, Status, Text, text};
use open_shen_common::proto::{MailAttachment, MailBody, MailText, mail_body};
use open_shen_proto::game::ActionReasonType;
use open_shen_protobuf::Message;
use open_shen_types::{
    AccountId, CloseReason, ItemLimitType, PermissionSet, Retcode, Uid, UnixMillis,
};
use tracing::warn;

use super::clock::{clock_lines, next_offset};
use super::{
    AdminError, AdminOp, AdminOutcome, AdminRequest, AnnounceOp, Caller, CallerInfo, ClockOp,
    CommandLine, ExportedBlock, ExportedPlayer, GrantItemsOp, ProtoOp, SendMailOp, StandingChange,
    SuggestCommandReq, SuggestCommandRsp, WorldMembersOp, admin_op, check_grant,
};
use crate::address::identity::{Region, Scope, ServerId, ServiceKind};
use crate::address::subject::{Subject, SubjectError};
use crate::address::typed::{Route, Rpc};
use crate::broker::Broker;
use crate::broker::incoming::FailStatus;
use crate::catalogue::{dbgate, game, gate, multi, node, sdk};
use crate::error::BrokerError;
use crate::multi::{Partition, PartitionMap};
use crate::presence::ServerState;
use crate::proto::{
    AccountIdReq, AccountInfo, AccountRsp, AddOfflineOpReq, AddOfflineOpRsp, AdminCommandReq,
    ApiKeyInfo, AuditEntry, BanAccountReq, BanUidReq, BlockData, CommandServersReq,
    CreateAccountReq, CreateApiKeyReq, CreateApiKeyRsp, DeadOfflineOp, DeleteDeadOfflineOpReq,
    FindPlayerReq, GetAccountReq, GrantItems, HoldLoginsReq, ImportBlocksReq, ImportPlayerReq,
    ImportPlayerRsp, KickOutcome, KickPlayerReq, ListApiKeysReq, ListAuditReq, ListCommandsReq,
    ListDeadOfflineOpsReq, ListOnlineReq, ListServersReq, ListSettingsReq, LoadBlocksReq,
    LoadPlayerReq, LocatePlayersReq, OfflineOp, OnlineCountReq, PlayerLocation, PlayerNickname,
    PlayerPresence, PlayerRowSummary, PutSettingReq, RegisteredCommand, RemoveCalendarEntriesReq,
    ReplacePermissionsReq, RevokeApiKeyReq, RevokeGlobalMailReq, RunCommandReq, RunCommandRsp,
    SaveResult, SendGlobalMailReq, SendMailReq, ServerAnnounce, ServerInfo, SetCalendarEntriesReq,
    SetPermissionsReq, UidReq, UidStandingRsp, find_player_req, get_account_req, offline_op,
};
use crate::settings::{ClockSetting, StopServerWindow, clock_key, maintenance_key};
use crate::wire::envelope::Context;
use crate::wire::operator::OperatorKey;

/// Sends each admin op to the server that owns it, and writes one audit row per call.
#[derive(Clone)]
pub struct AdminRouter {
    pub(super) broker: Broker,
    /// Signs the sdk calls in `sdk::SIGNED_RPCS`, so a leaf region's sdk serves them.
    operator: Option<Arc<OperatorKey>>,
}

impl AdminRouter {
    pub fn new(broker: Broker) -> Self {
        Self { broker, operator: None }
    }

    /// This router, signing its account calls as the key's account.
    pub fn signed_by(&self, key: Arc<OperatorKey>) -> Self {
        Self { operator: Some(key), ..self.clone() }
    }

    pub async fn run(&self, request: AdminRequest) -> Result<AdminOutcome, AdminError> {
        let scope = self.scope(request.region.as_ref());
        let routed = self.route(&scope, &request).await;
        let op = match &request.op.op {
            Some(admin_op::Op::Custom(custom)) => custom.name.as_str(),
            op => op_name(op.as_ref()),
        };

        let (caller, target) = (&request.caller, request.target);
        self.finish_outcome(caller, op, &scope, target, request.line, routed)
            .await
    }

    /// A raw line for a game that registered its first word, audited here only if none answers.
    pub async fn run_command(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: RunCommandReq,
    ) -> Result<AdminOutcome, AdminError> {
        let scope = self.scope(region.as_ref());
        let name = request.line.split_whitespace().next().unwrap_or_default();
        let op = format!("run {name}");
        let target = Uid(request.target_uid);
        let line = CommandLine {
            typed: request.line.clone(),
            canonical: String::new(),
        };

        match self.ask_runner(caller, &scope, request).await {
            Ok(rsp) => AdminError::from_run_rsp(target, rsp),
            Err(error) => {
                let target = (target.0 != 0).then_some(target);
                let failed: Result<AdminOutcome, _> = Err(error);
                self.finish_line(caller, &op, &scope, target, Some(line), failed)
                    .await
            }
        }
    }

    /// Node's command table with the stock rows, each with its tree.
    ///
    /// Writes no audit row, as completion and the line check read it on every call.
    pub async fn commands(
        &self,
        region: Option<Region>,
    ) -> Result<Vec<RegisteredCommand>, AdminError> {
        let scope = self.scope(region.as_ref());
        let request = ListCommandsReq { stock: true, ..ListCommandsReq::default() };
        let rsp = self
            .ask(node::COMMANDS_LIST.to(&scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp.commands)
    }

    /// What may come at the cursor, asked of the target's game, else the lowest live one.
    ///
    /// Writes no audit row, as completion asks on every keystroke.
    pub async fn suggest(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: SuggestCommandReq,
    ) -> Result<SuggestCommandRsp, AdminError> {
        let scope = self.scope(region.as_ref());
        let holding = match request.target_uid {
            0 => None,
            uid => self.locate(&scope, Uid(uid)).await?,
        };
        let game = match holding {
            Some(game) => game,
            None => self.lowest_live_game(&scope).await?,
        };

        let request = SuggestCommandReq { caller: Some(CallerInfo::from(caller)), ..request };
        let rsp = self
            .ask(game::ADMIN_SUGGEST.to(&scope, game), &request, "game")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp)
    }

    /// `held` is the caller's own set.
    ///
    /// A set given at creation passes the grant guard.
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
        line: Option<CommandLine>,
    ) -> Result<AccountInfo, AdminError> {
        let op = format!("set_permissions {}", request.account_id);
        let changed = self.write_permissions(held, &request).await;
        let scope = self.broker.scope().clone();

        self.finish_line(caller, &op, &scope, None, line, changed)
            .await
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

    /// A uid node lacks but dbgate stores is offline.
    ///
    /// One neither knows is left out.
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
            true => Err(AdminError::BadArgument(
                "Name at least one player to look up.".to_owned(),
            )),
            false => self.statuses(&scope, &uids).await,
        };

        self.finish(caller, "player_status", &scope, target, located)
            .await
    }

    /// Online players whose nickname starts with `prefix` in any case, lowest uid first.
    ///
    /// Writes no audit row, as completion asks on every keystroke.
    pub async fn list_online(
        &self,
        region: Option<Region>,
        prefix: &str,
    ) -> Result<Vec<PlayerNickname>, AdminError> {
        let scope = self.scope(region.as_ref());
        let request = ListOnlineReq {
            prefix: prefix.to_owned(),
            ..ListOnlineReq::default()
        };
        let rsp = self
            .ask(node::PLAYER_ONLINE.to(&scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp.players)
    }

    /// Every player in the world `uid` is in, lowest uid first, asked of the game hosting it.
    ///
    /// Writes no audit row: each op the selector then fans out to writes its own.
    pub async fn world_members(&self, caller: &Caller, uid: Uid) -> Result<Vec<Uid>, AdminError> {
        let scope = self.broker.scope().clone();
        let members = WorldMembersOp::default();
        let request = AdminRequest {
            caller: caller.clone(),
            region: None,
            target: Some(uid),
            server: None,
            op: AdminOp {
                op: Some(admin_op::Op::WorldMembers(members)),
                ..AdminOp::default()
            },
            line: None,
            language: None,
            // The op needs no node, so an empty set passes the game's check without a warning.
            grants: Some(PermissionSet::empty()),
        };

        let lines = match self.on_game(&scope, uid, &request).await {
            // A game older than the op reads it as unset.
            Err(AdminError::WrongServer) => {
                return Err(AdminError::BadArgument(format!(
                    "The game of player {uid} is too old for @w. Update it, then try again."
                )));
            }
            listed => listed?.texts(),
        };
        lines
            .iter()
            .map(Text::to_plain)
            .map(|line| match line.parse() {
                Ok(member) => Ok(Uid(member)),
                Err(_) => Err(AdminError::Internal(format!(
                    "the game listed {line:?} as a uid"
                ))),
            })
            .collect()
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

    /// The last save of a player and every block.
    ///
    /// An online player's unsaved changes are missing.
    pub async fn export_player(
        &self,
        caller: &Caller,
        region: Option<Region>,
        uid: Uid,
    ) -> Result<ExportedPlayer, AdminError> {
        let scope = self.scope(region.as_ref());
        let exported = self.export(&scope, uid).await;

        self.finish(caller, "export_player", &scope, Some(uid), exported)
            .await
    }

    /// Replaces the whole stored player with the export.
    ///
    /// Returns the stored version after it.
    pub async fn import_player(
        &self,
        caller: &Caller,
        region: Option<Region>,
        uid: Uid,
        player: ExportedPlayer,
        expected_data_version: u32,
    ) -> Result<u32, AdminError> {
        let scope = self.scope(region.as_ref());
        let imported = self
            .import(&scope, uid, player, expected_data_version)
            .await;

        self.finish(caller, "import_player", &scope, Some(uid), imported)
            .await
    }

    /// sdk's `account.changed` kicks the sessions, so the router sends no kick.
    pub async fn ban_account(
        &self,
        caller: &Caller,
        request: BanAccountReq,
    ) -> Result<AccountInfo, AdminError> {
        let id = request.account_id;
        let op = format!("ban_account {id}");
        let banned = self.standing(&sdk::ACCOUNT_BAN, &request, id).await;
        let scope = self.broker.scope().clone();

        self.finish(caller, &op, &scope, None, banned).await
    }

    pub async fn account_standing(
        &self,
        caller: &Caller,
        change: StandingChange,
        account: AccountId,
    ) -> Result<AccountInfo, AdminError> {
        let (rpc, name) = match change {
            StandingChange::Unban => (&sdk::ACCOUNT_UNBAN, "unban_account"),
            StandingChange::Delete => (&sdk::ACCOUNT_DELETE, "delete_account"),
            StandingChange::Reactivate => (&sdk::ACCOUNT_REACTIVATE, "reactivate_account"),
        };

        let op = format!("{name} {}", account.0);
        let request = AccountIdReq { account_id: account.0, ..AccountIdReq::default() };

        let changed = self.standing(rpc, &request, account.0).await;
        let scope = self.broker.scope().clone();

        self.finish(caller, &op, &scope, None, changed).await
    }

    /// Kicks the uid through node after dbgate's ban.
    ///
    /// A ban ending in the past is refused.
    pub async fn ban_uid(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: BanUidReq,
    ) -> Result<UidStandingRsp, AdminError> {
        let scope = self.scope(region.as_ref());
        let uid = Uid(request.uid);
        let banned = match request.until_ms {
            until_ms if until_ms != 0 && until_ms <= UnixMillis::now().0 => {
                Err(AdminError::BadArgument(
                    "The ban ends in the past. Give an end in the future.".to_owned(),
                ))
            }
            _ => {
                let kick = Kick::After("banned");
                self.uid_standing_call(&scope, &dbgate::PLAYER_BAN, &request, uid, kick)
                    .await
            }
        };

        self.finish(caller, "ban_player", &scope, Some(uid), banned)
            .await
    }

    /// A delete kicks the uid's session like a ban.
    pub async fn uid_standing(
        &self,
        caller: &Caller,
        region: Option<Region>,
        change: StandingChange,
        uid: Uid,
    ) -> Result<UidStandingRsp, AdminError> {
        let scope = self.scope(region.as_ref());
        let (rpc, op, kick) = match change {
            StandingChange::Unban => (&dbgate::PLAYER_UNBAN, "unban_player", Kick::No),
            StandingChange::Delete => (
                &dbgate::PLAYER_DELETE,
                "delete_player",
                Kick::After("deleted"),
            ),
            StandingChange::Reactivate => {
                (&dbgate::PLAYER_REACTIVATE, "reactivate_player", Kick::No)
            }
        };
        let request = UidReq { uid: uid.0, ..UidReq::default() };

        let changed = self
            .uid_standing_call(&scope, rpc, &request, uid, kick)
            .await;

        self.finish(caller, op, &scope, Some(uid), changed).await
    }

    /// `created_before_ms` 0 becomes the send time.
    ///
    /// Returns the mail's id.
    pub async fn send_global_mail(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: SendGlobalMailReq,
    ) -> Result<u32, AdminError> {
        let scope = self.scope(region.as_ref());
        let created_before_ms = match request.created_before_ms {
            0 => UnixMillis::now().0,
            set => set,
        };

        let request = SendGlobalMailReq { created_before_ms, ..request };

        let route = multi::MAIL_GLOBAL_SEND.to(&scope, PartitionMap::REGION.0);
        let sent = self.ask(route, &request, "multi").await;
        let sent = sent.and_then(|rsp| check(rsp.retcode).map(|()| rsp.id));

        self.finish(caller, "send_global_mail", &scope, None, sent)
            .await
    }

    pub async fn revoke_global_mail(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: RevokeGlobalMailReq,
    ) -> Result<(), AdminError> {
        let scope = self.scope(region.as_ref());
        let op = format!("revoke_global_mail {}", request.id);

        let route = multi::MAIL_GLOBAL_REVOKE.to(&scope, PartitionMap::REGION.0);
        let revoked = self.ask(route, &request, "multi").await;
        let revoked = revoked.and_then(|rsp| check(rsp.retcode));

        self.finish(caller, &op, &scope, None, revoked).await
    }

    pub async fn set_calendar_entries(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: SetCalendarEntriesReq,
    ) -> Result<(), AdminError> {
        let scope = self.scope(region.as_ref());
        let set = self.set_calendar(&scope, &request).await;

        self.finish(caller, "set_calendar_entries", &scope, None, set)
            .await
    }

    pub async fn remove_calendar_entries(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: RemoveCalendarEntriesReq,
    ) -> Result<(), AdminError> {
        let scope = self.scope(region.as_ref());

        let route = multi::ACTIVITY_CALENDAR_REMOVE.to(&scope, PartitionMap::REGION.0);
        let removed = self.ask(route, &request, "multi").await;
        let removed = removed.and_then(|rsp| check(rsp.retcode));

        self.finish(caller, "remove_calendar_entries", &scope, None, removed)
            .await
    }

    pub async fn list_dead_ops(
        &self,
        caller: &Caller,
        region: Option<Region>,
        request: ListDeadOfflineOpsReq,
    ) -> Result<Vec<DeadOfflineOp>, AdminError> {
        let scope = self.scope(region.as_ref());
        let target = (request.uid != 0).then_some(Uid(request.uid));
        let request = ListDeadOfflineOpsReq {
            limit: match request.limit {
                0 => MAX_DEAD_LIST,
                limit => limit,
            },
            ..request
        };

        let route = dbgate::OFFLINE_OP_DEAD_LIST.to(&scope);
        let listed = self.ask(route, &request, "dbgate").await;
        let listed = listed.and_then(|rsp| check(rsp.retcode).map(|()| rsp.ops));

        self.finish(caller, "list_dead_ops", &scope, target, listed)
            .await
    }

    /// The parked payload as `OfflineOp` JSON, or as base64 with the error when it does not decode.
    pub async fn show_dead_op(
        &self,
        caller: &Caller,
        region: Option<Region>,
        uid: Uid,
        seq: u64,
    ) -> Result<String, AdminError> {
        let scope = self.scope(region.as_ref());
        let op = format!("show_dead_op {seq}");

        let row = self.read_dead(&scope, uid, seq).await;
        let shown = row.map(|row| match OfflineOp::decode(&row.payload) {
            Ok(parked) => parked.to_json(),
            Err(error) => format!("{} (does not decode: {error})", BASE64.encode(&row.payload)),
        });

        self.finish(caller, &op, &scope, Some(uid), shown).await
    }

    /// Re-adds the op under its `replay_request`, so a retried replay is queued once.
    pub async fn replay_dead_op(
        &self,
        caller: &Caller,
        region: Option<Region>,
        uid: Uid,
        seq: u64,
    ) -> Result<(u64, bool), AdminError> {
        let scope = self.scope(region.as_ref());
        let op = format!("replay_dead_op {seq}");
        let replayed = self.replay(&scope, uid, seq).await;

        self.finish(caller, &op, &scope, Some(uid), replayed).await
    }

    pub async fn discard_dead_op(
        &self,
        caller: &Caller,
        region: Option<Region>,
        uid: Uid,
        seq: u64,
    ) -> Result<(), AdminError> {
        let scope = self.scope(region.as_ref());
        let op = format!("discard_dead_op {seq}");

        let deleted = self.delete_dead(&scope, uid, seq).await;
        let discarded = match deleted {
            Ok(true) => Ok(()),
            Ok(false) => Err(dead_missing(uid, seq)),
            Err(error) => Err(error),
        };

        self.finish(caller, &op, &scope, Some(uid), discarded).await
    }

    /// One line per gate in server id order.
    ///
    /// One failing gate stops none, all failing is Err.
    pub async fn proto_op(
        &self,
        caller: &Caller,
        region: Option<Region>,
        op: ProtoOp,
        line: Option<CommandLine>,
    ) -> Result<AdminOutcome, AdminError> {
        let scope = self.scope(region.as_ref());
        let name = match &op {
            ProtoOp::Remap(remap) => format!("proto_remap {}", remap.version),
            ProtoOp::ClearRemaps(clear) => format!("proto_clear_remaps {}", clear.version),
            ProtoOp::LoadSchema(load) => format!("proto_load_schema {}", load.version),
        };

        let sent = self.each_gate(&scope, &op).await;
        let outcome = match &sent {
            Ok(report) if report.failed > 0 => {
                format!("{} of {} gates failed", report.failed, report.gates)
            }
            Ok(_) => "ok".to_owned(),
            Err(error) => error.to_string(),
        };

        self.write_line(caller, &name, &scope, None, line, outcome)
            .await;

        match sent? {
            report if report.unreached == report.gates => {
                Err(AdminError::Unavailable("gate".to_owned()))
            }
            report if report.failed == report.gates => {
                let lines: Vec<String> = report.lines.iter().map(Text::to_plain).collect();
                Err(AdminError::BadArgument(lines.join(" ")))
            }
            report => {
                let status = match report.failed {
                    0 => Status::Success,
                    _ => Status::Warning,
                };
                let reply = Reply { status, lines: report.lines, breaks: Vec::new() };

                Ok(AdminOutcome::from_reply(&reply))
            }
        }
    }

    /// `None` clears the runtime window, so dispatch falls back to its config's.
    pub async fn set_maintenance(
        &self,
        caller: &Caller,
        region: Region,
        window: Option<StopServerWindow>,
    ) -> Result<(), AdminError> {
        let op = match window {
            Some(_) => "set_maintenance",
            None => "clear_maintenance",
        };
        let put = self.put_maintenance(caller, &region, window.as_ref()).await;
        let scope = Scope::Region(region);

        self.finish(caller, op, &scope, None, put).await
    }

    pub async fn list_audit(
        &self,
        caller: &Caller,
        request: ListAuditReq,
    ) -> Result<Vec<AuditEntry>, AdminError> {
        let target = (request.target_uid != 0).then_some(Uid(request.target_uid));
        let route = sdk::AUDIT_LIST.to(self.broker.scope());

        let listed = self.ask(route, &request, SDK).await;
        let listed = listed.and_then(|rsp| check(rsp.retcode).map(|()| rsp.entries));
        let scope = self.broker.scope().clone();

        self.finish(caller, "list_audit", &scope, target, listed)
            .await
    }

    /// `held` must cover both sets.
    ///
    /// Returns how many accounts changed.
    pub async fn replace_permissions(
        &self,
        caller: &Caller,
        held: &PermissionSet,
        request: ReplacePermissionsReq,
        line: Option<CommandLine>,
    ) -> Result<u32, AdminError> {
        let op = format!("replace_permissions [{}] [{}]", request.from, request.to);
        let replaced = self.replace(held, &request).await;
        let scope = self.broker.scope().clone();

        self.finish_line(caller, &op, &scope, None, line, replaced)
            .await
    }

    /// The key is in the reply only, never in the audit row.
    pub async fn create_api_key(
        &self,
        caller: &Caller,
        name: &str,
    ) -> Result<CreateApiKeyRsp, AdminError> {
        let op = format!("create_api_key {name}");
        let created = self.issue_api_key(caller, name).await;
        let scope = self.broker.scope().clone();

        self.finish(caller, &op, &scope, None, created).await
    }

    pub async fn list_api_keys(&self, caller: &Caller) -> Result<Vec<ApiKeyInfo>, AdminError> {
        let route = sdk::API_KEY_LIST.to(self.broker.scope());
        let listed = self.ask(route, &ListApiKeysReq::default(), SDK).await;
        let listed = listed.and_then(|rsp| check(rsp.retcode).map(|()| rsp.keys));
        let scope = self.broker.scope().clone();

        self.finish(caller, "list_api_keys", &scope, None, listed)
            .await
    }

    /// The next `/api/v1` call with the key is refused, with no restart.
    pub async fn revoke_api_key(&self, caller: &Caller, name: &str) -> Result<(), AdminError> {
        let op = format!("revoke_api_key {name}");
        let revoked = self.delete_api_key(name).await;
        let scope = self.broker.scope().clone();

        self.finish(caller, &op, &scope, None, revoked).await
    }

    pub(super) fn scope(&self, region: Option<&Region>) -> Scope {
        match region {
            Some(region) => Scope::Region(region.clone()),
            None => self.broker.scope().clone(),
        }
    }

    async fn ask<Q: Message, R: Message>(
        &self,
        route: Result<Route<Q, R>, SubjectError>,
        request: &Q,
        service: &'static str,
    ) -> Result<R, AdminError> {
        let route = route.map_err(|error| AdminError::Internal(error.to_string()))?;
        let context = Context::new_trace();
        let rsp = match &self.operator {
            Some(key) if signed(&route.subject) => {
                let broker = &self.broker;
                broker.request_signed(&route, request, &context, key).await
            }
            _ => self.broker.request(&route, request, &context).await,
        };

        rsp.map_err(|error| broker_error(service, error))
    }

    /// The router's own lines read as success and a queued op as info; a game keeps its status.
    async fn route(
        &self,
        scope: &Scope,
        request: &AdminRequest,
    ) -> Result<AdminOutcome, AdminError> {
        let Some(op) = &request.op.op else {
            return Err(AdminError::BadArgument(
                "The request names no operation.".to_owned(),
            ));
        };

        let lines = match (op, request.target) {
            (admin_op::Op::OnlineCount(_), _) => self.online_count(scope).await,
            (admin_op::Op::Announce(announce), _) => self.announce(scope, announce).await,
            (admin_op::Op::QuestReport(_), _) => return self.quest_report(scope, request).await,
            (admin_op::Op::Clock(clock), _) => self.set_clock(scope, &request.caller, clock).await,
            (_, None) => Err(AdminError::BadArgument(
                "This operation needs a target player.".to_owned(),
            )),
            (admin_op::Op::Kick(_), Some(uid)) => self.kick(scope, uid).await,
            (admin_op::Op::SendMail(mail), Some(uid)) => self.send_mail(scope, uid, mail).await,
            (admin_op::Op::AuditResult(verdict), Some(uid)) => {
                let op = offline_op::Op::AuditResult(verdict.clone());
                return self.queue(scope, uid, op).await;
            }
            (admin_op::Op::ChargeBack(charge), Some(uid)) => {
                let op = offline_op::Op::ChargeBack(charge.clone());
                return self.queue(scope, uid, op).await;
            }
            (admin_op::Op::AvatarRenameAuditResult(verdict), Some(uid)) => {
                let op = offline_op::Op::AvatarRenameAuditResult(verdict.clone());
                return self.queue(scope, uid, op).await;
            }
            (admin_op::Op::ResetAvatarRename(reset), Some(uid)) => {
                let op = offline_op::Op::ResetAvatarRename(reset.clone());
                return self.queue(scope, uid, op).await;
            }
            (admin_op::Op::GrantItems(grant), Some(uid)) => {
                return match self.on_game(scope, uid, request).await {
                    Err(AdminError::PlayerOffline(offline)) if offline == uid => {
                        self.queue_grant(scope, uid, grant).await
                    }
                    ran => ran,
                };
            }
            (admin_op::Op::TeleportToPlayer(_), Some(uid)) => {
                let action = "teleport to a player";
                return self.on_newer_game(scope, uid, request, action).await;
            }
            (admin_op::Op::GrantWeapon(_), Some(uid)) => {
                let action = "give a weapon at a chosen level";
                return self.on_newer_game(scope, uid, request, action).await;
            }
            (_, Some(uid)) => return self.on_game(scope, uid, request).await,
        };

        lines.map(|lines| {
            let reply = Reply { status: Status::Success, lines, breaks: Vec::new() };
            AdminOutcome::from_reply(&reply)
        })
    }

    /// `on_game` for an op newer than the first release.
    ///
    /// A game older than the op reads it as unset, so it asks for an update.
    async fn on_newer_game(
        &self,
        scope: &Scope,
        uid: Uid,
        request: &AdminRequest,
        action: &str,
    ) -> Result<AdminOutcome, AdminError> {
        match self.on_game(scope, uid, request).await {
            Err(AdminError::WrongServer) => Err(AdminError::BadArgument(format!(
                "The game server of player {uid} must be updated before it can {action}."
            ))),
            ran => ran,
        }
    }

    async fn kick(&self, scope: &Scope, uid: Uid) -> Result<Vec<Text>, AdminError> {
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

        Ok(vec![text!("Kicked player {uid:player}.", uid)])
    }

    async fn online_count(&self, scope: &Scope) -> Result<Vec<Text>, AdminError> {
        let request = OnlineCountReq::default();
        let rsp = self
            .ask(node::PLAYER_COUNT.to(scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        let mut lines = vec![players_online(rsp.total)];
        for game in &rsp.games {
            let (id, online, saving) = (game.game_id, game.online, game.save_wait);
            let line = text!("Game {id:value} has ", id)
                .counted(online.into(), "player", "players")
                .plain(" online and ")
                .value(thousands(saving.into()))
                .plain(" saving.");
            lines.push(line);
        }

        Ok(lines)
    }

    async fn announce(&self, scope: &Scope, op: &AnnounceOp) -> Result<Vec<Text>, AdminError> {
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

        let line = Text::new()
            .plain("Showed the announcement to every online player for ")
            .counted(op.seconds.into(), "second", "seconds")
            .plain(".");

        Ok(vec![line])
    }

    async fn send_mail(
        &self,
        scope: &Scope,
        uid: Uid,
        op: &SendMailOp,
    ) -> Result<Vec<Text>, AdminError> {
        let partition = self.partition_of(scope, uid).await?;
        let request = SendMailReq {
            to_uid: uid.0,
            mail: Some(text_mail(op)),
            ..SendMailReq::default()
        };

        let route = multi::MAIL_SEND.to(scope, partition.0);
        let rsp = self.ask(route, &request, "multi").await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => Ok(vec![text!(
                "Sent mail {mail:value} to player {uid:player}.",
                mail = rsp.mail_id,
                uid
            )]),
            Retcode::PLAYER_NOT_EXIST => Err(AdminError::NotFound(format!("player {uid}"))),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    /// Queued by multi for the next login.
    async fn queue_grant(
        &self,
        scope: &Scope,
        uid: Uid,
        op: &GrantItemsOp,
    ) -> Result<AdminOutcome, AdminError> {
        let grant = GrantItems {
            items: op.items.clone(),
            reason: GM_REASON,
            item_limit_type: ItemLimitType::GM.0,
            ..GrantItems::default()
        };
        let op = offline_op(offline_op::Op::GrantItems(grant));
        self.add_offline_op(scope, uid, op, fresh_request_id())
            .await?;

        let queued = text!(
            "Player {uid:player} is offline, so the items wait for their next login.",
            uid
        );

        Ok(AdminOutcome::from_reply(&Reply::info(queued)))
    }

    /// Multi pushes it to the game an online player is on, else it applies at the next login.
    async fn queue(
        &self,
        scope: &Scope,
        uid: Uid,
        op: offline_op::Op,
    ) -> Result<AdminOutcome, AdminError> {
        let added = self
            .add_offline_op(scope, uid, offline_op(op), fresh_request_id())
            .await?;
        let queued = text!(
            "Queued change {seq:value} for player {uid:player}. It applies on their game now, or \
             at their next login.",
            seq = added.seq,
            uid
        );

        Ok(AdminOutcome::from_reply(&Reply::info(queued)))
    }

    /// A maybe-queued add is resent once under the same request id, which multi queues once.
    async fn add_offline_op(
        &self,
        scope: &Scope,
        uid: Uid,
        op: OfflineOp,
        request_id: u64,
    ) -> Result<AddOfflineOpRsp, AdminError> {
        let partition = self.partition_of(scope, uid).await?;
        let request = AddOfflineOpReq {
            uid: uid.0,
            op: Some(op),
            request_id,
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
            Retcode::SUCC => Ok(rsp),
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

    pub(super) async fn servers(
        &self,
        scope: &Scope,
        kind: u32,
    ) -> Result<Vec<ServerInfo>, AdminError> {
        let request = ListServersReq { kind, ..ListServersReq::default() };
        let rsp = self
            .ask(node::SERVER_LIST.to(scope), &request, "node")
            .await?;
        check(rsp.retcode)?;

        Ok(rsp.servers)
    }

    /// The target's game when it registered the command, else the lowest that did.
    async fn ask_runner(
        &self,
        caller: &Caller,
        scope: &Scope,
        mut request: RunCommandReq,
    ) -> Result<RunCommandRsp, AdminError> {
        let Some(name) = request.line.split_whitespace().next() else {
            return Err(AdminError::BadArgument(
                "The command line is empty.".to_owned(),
            ));
        };

        let games = self.command_servers(scope, name, false).await?;
        let Some(&lowest) = games.iter().min() else {
            return Err(AdminError::UnknownCommand(format!(
                "No game runs a command called {name}."
            )));
        };

        let target = Uid(request.target_uid);
        let holding = match request.target_uid {
            0 => None,
            _ => self.locate(scope, target).await?,
        };

        let registered = holding.filter(|game| games.contains(&game.get()));
        let game = registered.or(ServerId::new(lowest));
        let game = game.ok_or_else(|| AdminError::Internal("node listed game 0".to_owned()))?;

        let language = request.caller.take().map(|sent| sent.language);
        let caller = CallerInfo {
            language: language.unwrap_or_default(),
            ..CallerInfo::from(caller)
        };
        let request = RunCommandReq { caller: Some(caller), ..request };
        let route = game::ADMIN_RUN.to(scope, game);
        let route = route.map_err(|error| AdminError::Internal(error.to_string()))?;
        let context = Context::new_trace();
        let rsp = self
            .broker
            .request_with_timeout(&route, &request, &context, RUN_TIMEOUT)
            .await;

        rsp.map_err(|error| broker_error("game", error))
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
        let rsp = self.ask(route, request, SDK).await?;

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
            warn!(account = id, %error, "an account's stored permission set does not parse");
            AdminError::Internal(format!(
                "account {id} holds a permission set that does not parse"
            ))
        })?;

        check_grant(held, &granted, &current)?;

        let write = SetPermissionsReq {
            account_id: id,
            permissions: granted.to_db_string(),
            ..SetPermissionsReq::default()
        };

        let route = sdk::ACCOUNT_SET_PERMISSIONS.to(self.broker.scope());
        let rsp = self.ask(route, &write, SDK).await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => answered(rsp.account),
            Retcode::ACCOUNT_NOT_EXIST => Err(AdminError::NotFound(format!("account {id}"))),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    async fn read_account(&self, request: &GetAccountReq) -> Result<AccountInfo, AdminError> {
        let Some(key) = account_key(request) else {
            return Err(AdminError::BadArgument(
                "Name the account by its id or its username.".to_owned(),
            ));
        };

        let route = sdk::ACCOUNT_GET.to(self.broker.scope());
        let rsp = self.ask(route, request, SDK).await?;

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

    /// The target's game runs it.
    ///
    /// A move between locate and call locates again.
    async fn on_game(
        &self,
        scope: &Scope,
        uid: Uid,
        request: &AdminRequest,
    ) -> Result<AdminOutcome, AdminError> {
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

    async fn statuses(
        &self,
        scope: &Scope,
        uids: &[Uid],
    ) -> Result<Vec<PlayerLocation>, AdminError> {
        let mut located = self.locate_all(scope, uids).await?;
        for &uid in uids {
            if located.iter().any(|player| player.uid == uid.0) {
                continue;
            }

            let stored = FindPlayerReq {
                by: Some(find_player_req::By::Uid(uid.0)),
                ..FindPlayerReq::default()
            };

            if self.find(scope, &stored).await?.is_empty() {
                continue;
            }

            located.push(PlayerLocation {
                uid: uid.0,
                presence: PlayerPresence::OFFLINE,
                ..PlayerLocation::default()
            });
        }

        Ok(located)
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

    /// The game holding `uid` online.
    ///
    /// Save-wait and unknown count as offline.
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

    /// Fails unless `game` runs the command `name`.
    ///
    /// Matches names only: another game's alias may be this name, and that game would not run it.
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
            "Game {game} has no command called {name}."
        )))
    }

    async fn send(
        &self,
        scope: &Scope,
        game: ServerId,
        uid: Uid,
        request: &AdminRequest,
    ) -> Result<AdminOutcome, AdminError> {
        let caller = CallerInfo {
            grants: request.grants.as_ref().map(PermissionSet::to_db_string),
            language: request.language.clone().unwrap_or_default(),
            ..CallerInfo::from(&request.caller)
        };
        let command = AdminCommandReq {
            uid: uid.0,
            caller: Some(caller),
            op: Some(request.op.clone()),
            ..AdminCommandReq::default()
        };
        let route = game::ADMIN_COMMAND.to(scope, game);
        let rsp = self.ask(route, &command, "game").await?;

        AdminError::from_command_rsp(uid, rsp)
    }

    /// Uid 0 to the named game, else the lowest live one.
    async fn quest_report(
        &self,
        scope: &Scope,
        request: &AdminRequest,
    ) -> Result<AdminOutcome, AdminError> {
        let game = match request.server {
            Some(game) => game,
            None => self.lowest_live_game(scope).await?,
        };

        self.send(scope, game, Uid(0), request).await
    }

    async fn lowest_live_game(&self, scope: &Scope) -> Result<ServerId, AdminError> {
        let games = self
            .servers(scope, u32::from(ServiceKind::Game as u8))
            .await?;
        let live = games
            .iter()
            .filter(|game| ServerState::from_status(game.status) == ServerState::Live)
            .filter_map(|game| ServerId::new(game.server_id))
            .min();

        live.ok_or_else(|| AdminError::Unavailable("game".to_owned()))
    }

    async fn standing<Q: Message>(
        &self,
        rpc: &Rpc<Q, AccountRsp>,
        request: &Q,
        account_id: u32,
    ) -> Result<AccountInfo, AdminError> {
        let rsp = self.ask(rpc.to(self.broker.scope()), request, SDK).await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => answered(rsp.account),
            Retcode::ACCOUNT_NOT_EXIST => {
                Err(AdminError::NotFound(format!("account {account_id}")))
            }
            Retcode::FAIL => Err(AdminError::BadArgument(rsp.reason)),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    /// Not being online is fine for the kick that follows a ban or a delete.
    async fn uid_standing_call<Q: Message>(
        &self,
        scope: &Scope,
        rpc: &Rpc<Q, UidStandingRsp>,
        request: &Q,
        uid: Uid,
        kick: Kick,
    ) -> Result<UidStandingRsp, AdminError> {
        let rsp = self.ask(rpc.to(scope), request, "dbgate").await?;
        match Retcode(rsp.retcode) {
            Retcode::SUCC => {}
            Retcode::ACCOUNT_NOT_EXIST => {
                return Err(AdminError::NotFound(format!("player {uid}")));
            }
            refused => return Err(AdminError::Rejected(refused)),
        }

        if let Kick::After(done) = kick {
            match self.kick(scope, uid).await {
                Ok(_) | Err(AdminError::PlayerOffline(_)) => {}
                Err(error) => {
                    return Err(AdminError::Internal(format!(
                        "player {uid} {done}, but the kick failed: {error}"
                    )));
                }
            }
        }

        Ok(rsp)
    }

    async fn set_calendar(
        &self,
        scope: &Scope,
        request: &SetCalendarEntriesReq,
    ) -> Result<(), AdminError> {
        for entry in &request.entries {
            let (kind, id) = (entry.kind, entry.id);
            if !CALENDAR_KINDS.contains(&kind) {
                return Err(AdminError::BadArgument(format!(
                    "Calendar entry {kind}/{id} has an unknown kind."
                )));
            }

            if entry.begin_ms >= entry.end_ms {
                return Err(AdminError::BadArgument(format!(
                    "Calendar entry {kind}/{id} does not end after it begins."
                )));
            }
        }

        let route = multi::ACTIVITY_CALENDAR_SET.to(scope, PartitionMap::REGION.0);
        let rsp = self.ask(route, request, "multi").await?;

        check(rsp.retcode)
    }

    /// The one row at `(uid, seq)`, read through the list's cursor.
    async fn read_dead(
        &self,
        scope: &Scope,
        uid: Uid,
        seq: u64,
    ) -> Result<DeadOfflineOp, AdminError> {
        let request = ListDeadOfflineOpsReq {
            uid: uid.0,
            after_uid: uid.0,
            after_seq: seq.saturating_sub(1),
            limit: 1,
            ..ListDeadOfflineOpsReq::default()
        };

        let route = dbgate::OFFLINE_OP_DEAD_LIST.to(scope);
        let rsp = self.ask(route, &request, "dbgate").await?;
        check(rsp.retcode)?;

        let row = rsp.ops.into_iter().next();

        row.filter(|row| row.uid == uid.0 && row.seq == seq)
            .ok_or_else(|| dead_missing(uid, seq))
    }

    async fn delete_dead(&self, scope: &Scope, uid: Uid, seq: u64) -> Result<bool, AdminError> {
        let request = DeleteDeadOfflineOpReq {
            uid: uid.0,
            seq,
            ..DeleteDeadOfflineOpReq::default()
        };
        let route = dbgate::OFFLINE_OP_DEAD_DELETE.to(scope);
        let rsp = self.ask(route, &request, "dbgate").await?;
        check(rsp.retcode)?;

        Ok(rsp.deleted)
    }

    /// The add, then the delete, nothing in between.
    async fn replay(&self, scope: &Scope, uid: Uid, seq: u64) -> Result<(u64, bool), AdminError> {
        let row = self.read_dead(scope, uid, seq).await?;
        let Ok(op) = OfflineOp::decode(&row.payload) else {
            return Err(AdminError::BadArgument(format!(
                "Dead op {seq} for player {uid} does not decode, so it cannot be replayed. \
                 Discard it with offline-op dead discard {uid} {seq}."
            )));
        };

        let added = self
            .add_offline_op(scope, uid, op, row.replay_request)
            .await?;
        self.delete_dead(scope, uid, seq).await?;

        Ok((added.seq, added.duplicate))
    }

    async fn each_gate(&self, scope: &Scope, op: &ProtoOp) -> Result<GateReport, AdminError> {
        let mut gates: Vec<ServerId> = self
            .servers(scope, u32::from(ServiceKind::Gate as u8))
            .await?
            .iter()
            .filter_map(|gate| ServerId::new(gate.server_id))
            .collect();
        if gates.is_empty() {
            return Err(AdminError::Unavailable("gate".to_owned()));
        }

        gates.sort();

        let (verb, done, what, version) = gate_action(op);
        let versioned = format!("{what} {version}");
        let mut report = GateReport { gates: gates.len(), ..GateReport::default() };
        for gate in gates {
            let id = gate.get();
            match self.gate_op(scope, gate, op).await {
                Ok(warnings) => {
                    report.lines.push(text!(
                        "Gate {id:value} {done} {what} {version:value}.",
                        id,
                        done,
                        what,
                        version
                    ));
                    let indented = warnings
                        .iter()
                        .map(|warning| Text::from(format!("  {warning}")));
                    report.lines.extend(indented);
                }
                Err(error) => {
                    if matches!(error, AdminError::Unavailable(_) | AdminError::Timeout(_)) {
                        report.unreached += 1;
                    }
                    report.failed += 1;
                    report
                        .lines
                        .push(Text::from(gate_failure(id, verb, &versioned, &error)));
                }
            }
        }

        Ok(report)
    }

    /// A schema load's warnings, none for the others.
    async fn gate_op(
        &self,
        scope: &Scope,
        gate: ServerId,
        op: &ProtoOp,
    ) -> Result<Vec<String>, AdminError> {
        match op {
            ProtoOp::Remap(remap) => {
                let route = gate::PROTO_REMAP.to(scope, gate);
                let rsp = self.ask(route, remap, "gate").await?;
                gate_answer(rsp.retcode, rsp.error).map(|()| Vec::new())
            }
            ProtoOp::ClearRemaps(clear) => {
                let route = gate::PROTO_CLEAR_REMAPS.to(scope, gate);
                let rsp = self.ask(route, clear, "gate").await?;
                gate_answer(rsp.retcode, rsp.error).map(|()| Vec::new())
            }
            ProtoOp::LoadSchema(load) => {
                let route = gate::PROTO_LOAD_SCHEMA.to(scope, gate);
                let rsp = self.ask(route, load, "gate").await?;
                gate_answer(rsp.retcode, rsp.error).map(|()| rsp.warnings)
            }
        }
    }

    async fn put_maintenance(
        &self,
        caller: &Caller,
        region: &Region,
        window: Option<&StopServerWindow>,
    ) -> Result<(), AdminError> {
        let value_json = match window {
            Some(window) if window.begin_unix_secs >= window.end_unix_secs => {
                return Err(AdminError::BadArgument(
                    "The maintenance window does not end after it begins.".to_owned(),
                ));
            }
            Some(window) => serde_json::to_string(window)
                .map_err(|error| AdminError::Internal(error.to_string()))?,
            None => String::new(),
        };

        let request = PutSettingReq {
            key: maintenance_key(region),
            value_json,
            updated_by: caller.to_string(),
            ..PutSettingReq::default()
        };

        let route = sdk::SETTING_PUT.to(self.broker.scope());
        let rsp = self.ask(route, &request, SDK).await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => Ok(()),
            Retcode::FAIL => Err(AdminError::BadArgument(
                "The SDK server refused the maintenance setting.".to_owned(),
            )),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    /// Sdk's `clock/<region>` offset, read live.
    async fn set_clock(
        &self,
        scope: &Scope,
        caller: &Caller,
        op: &ClockOp,
    ) -> Result<Vec<Text>, AdminError> {
        let Scope::Region(region) = scope else {
            return Err(AdminError::BadArgument(
                "The clock belongs to a region. Name one.".to_owned(),
            ));
        };

        let Some(change) = &op.change else {
            return Err(AdminError::BadArgument(
                "The request names no clock change.".to_owned(),
            ));
        };

        let key = clock_key(region);
        let before = self.clock_offset(&key).await?;
        let now = UnixMillis::now();
        let after = next_offset(before, change, now)?;
        self.put_clock(caller, key, after).await?;

        Ok(clock_lines(region, before, after, now))
    }

    /// `None` for a stored value that does not read, which only a shift needs.
    async fn clock_offset(&self, key: &str) -> Result<Option<i64>, AdminError> {
        let request = ListSettingsReq {
            prefix: key.to_owned(),
            ..ListSettingsReq::default()
        };

        let route = sdk::SETTING_LIST.to(self.broker.scope());
        let rsp = self.ask(route, &request, SDK).await?;
        check(rsp.retcode)?;

        let Some(stored) = rsp.settings.iter().find(|setting| setting.key == key) else {
            return Ok(Some(0));
        };

        match ClockSetting::offset_of(&stored.value_json) {
            Ok(offset_ms) => Ok(Some(offset_ms)),
            Err(error) => {
                warn!("sdk's {key} does not read as a clock: {error}");
                Ok(None)
            }
        }
    }

    async fn put_clock(
        &self,
        caller: &Caller,
        key: String,
        offset_ms: i64,
    ) -> Result<(), AdminError> {
        let request = PutSettingReq {
            key,
            value_json: ClockSetting::value_of(offset_ms),
            updated_by: caller.to_string(),
            ..PutSettingReq::default()
        };
        let route = sdk::SETTING_PUT.to(self.broker.scope());
        let rsp = self.ask(route, &request, SDK).await?;

        check(rsp.retcode)
    }

    async fn replace(
        &self,
        held: &PermissionSet,
        request: &ReplacePermissionsReq,
    ) -> Result<u32, AdminError> {
        let from = parse_set(&request.from)?;
        let to = parse_set(&request.to)?;
        check_grant(held, &to, &from)?;

        let write = ReplacePermissionsReq {
            from: from.to_db_string(),
            to: to.to_db_string(),
            ..ReplacePermissionsReq::default()
        };

        let route = sdk::ACCOUNT_REPLACE_PERMISSIONS.to(self.broker.scope());
        let rsp = self.ask(route, &write, SDK).await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => Ok(rsp.changed),
            Retcode::FAIL => Err(AdminError::BadArgument(
                "The SDK server could not read the permission sets.".to_owned(),
            )),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    /// `created_by` is the token's own name, as the key list shows it.
    async fn issue_api_key(
        &self,
        caller: &Caller,
        name: &str,
    ) -> Result<CreateApiKeyRsp, AdminError> {
        let created_by = match caller {
            Caller::Token(token) => token.clone(),
            other => other.to_string(),
        };
        let request = CreateApiKeyReq {
            name: name.to_owned(),
            created_by,
            ..CreateApiKeyReq::default()
        };

        let route = sdk::API_KEY_CREATE.to(self.broker.scope());
        let rsp = self.ask(route, &request, SDK).await?;

        match Retcode(rsp.retcode) {
            Retcode::SUCC => Ok(rsp),
            Retcode::FAIL => Err(AdminError::BadArgument(rsp.reason)),
            refused => Err(AdminError::Rejected(refused)),
        }
    }

    async fn delete_api_key(&self, name: &str) -> Result<(), AdminError> {
        let request = RevokeApiKeyReq {
            name: name.to_owned(),
            ..RevokeApiKeyReq::default()
        };

        let route = sdk::API_KEY_REVOKE.to(self.broker.scope());
        let rsp = self.ask(route, &request, SDK).await?;
        check(rsp.retcode)?;

        match rsp.revoked {
            true => Ok(()),
            false => Err(AdminError::NotFound(format!("API key named {name}"))),
        }
    }

    async fn export(&self, scope: &Scope, uid: Uid) -> Result<ExportedPlayer, AdminError> {
        let request = LoadPlayerReq { uid: uid.0, ..LoadPlayerReq::default() };
        let rsp = self
            .ask(dbgate::PLAYER_LOAD.to(scope), &request, "dbgate")
            .await?;
        check(rsp.retcode)?;
        if !rsp.exists {
            return Err(AdminError::NotFound(format!("player {uid}")));
        }

        let mut blocks = rsp.blocks;
        if rsp.next_block_id != 0 {
            blocks.extend(self.blocks_after(scope, uid, rsp.next_block_id).await?);
        }

        let located = self.locate_all(scope, &[uid]).await?;
        let was_online = located.iter().any(|player| {
            player.uid == uid.0
                && matches!(
                    player.presence,
                    PlayerPresence::ONLINE | PlayerPresence::SAVE_WAIT
                )
        });

        Ok(ExportedPlayer {
            uid: uid.0,
            data_version: rsp.data_version,
            nickname: rsp.nickname,
            level: rsp.level,
            player_blob: rsp.blob,
            blocks: blocks.into_iter().map(exported_block).collect(),
            was_online,
            ..ExportedPlayer::default()
        })
    }

    /// Every stored block past `after`, page by page.
    async fn blocks_after(
        &self,
        scope: &Scope,
        uid: Uid,
        mut after: u32,
    ) -> Result<Vec<BlockData>, AdminError> {
        let mut blocks = Vec::new();
        loop {
            let request = LoadBlocksReq {
                uid: uid.0,
                after_block_id: after,
                ..LoadBlocksReq::default()
            };

            let page = self
                .ask(dbgate::BLOCK_LOAD.to(scope), &request, "dbgate")
                .await?;
            check(page.retcode)?;
            blocks.extend(page.blocks);

            match page.next_block_id {
                0 => return Ok(blocks),
                next if next <= after => {
                    return Err(AdminError::Internal(format!(
                        "dbgate paged blocks of {uid} backwards"
                    )));
                }
                next => after = next,
            }
        }
    }

    /// Imports in order: hold, check offline, then begin, block pages and commit in dbgate.
    async fn import(
        &self,
        scope: &Scope,
        uid: Uid,
        player: ExportedPlayer,
        expected_data_version: u32,
    ) -> Result<u32, AdminError> {
        if player.uid != uid.0 {
            return Err(AdminError::BadArgument(format!(
                "The export holds player {}, not player {uid}.",
                player.uid
            )));
        }

        check_block_ids(&player.blocks)?;
        self.hold(scope, uid).await?;
        let located = self.locate_all(scope, &[uid]).await?;
        let online = located
            .iter()
            .any(|row| row.uid == uid.0 && row.presence != PlayerPresence::OFFLINE);
        if online {
            return Err(must_be_offline(uid));
        }

        let pages = |check_only| {
            player.blocks.chunks(IMPORT_PAGE).map(move |page| {
                let blocks = page.iter().map(|block| BlockData {
                    block_id: block.block_id,
                    blob: block.blob.clone(),
                    ..BlockData::default()
                });
                ImportBlocksReq {
                    uid: uid.0,
                    expected_data_version,
                    blocks: blocks.collect(),
                    check_only,
                    ..ImportBlocksReq::default()
                }
            })
        };

        for page in pages(true) {
            self.import_step(uid, dbgate::PLAYER_IMPORT_BLOCKS.to(scope), &page)
                .await?;
        }

        let record = ImportPlayerReq {
            uid: uid.0,
            expected_data_version,
            nickname: player.nickname,
            level: player.level,
            blob: player.player_blob,
            block_ids: player.blocks.iter().map(|block| block.block_id).collect(),
            ..ImportPlayerReq::default()
        };

        self.import_step(uid, dbgate::PLAYER_IMPORT_BEGIN.to(scope), &record)
            .await?;

        for page in pages(false) {
            self.import_step(uid, dbgate::PLAYER_IMPORT_BLOCKS.to(scope), &page)
                .await?;
        }

        self.import_step(uid, dbgate::PLAYER_IMPORT_COMMIT.to(scope), &record)
            .await
    }

    /// The stored version once dbgate wrote the step.
    ///
    /// Its refusals become operator errors.
    async fn import_step<Q: Message>(
        &self,
        uid: Uid,
        route: Result<Route<Q, ImportPlayerRsp>, SubjectError>,
        request: &Q,
    ) -> Result<u32, AdminError> {
        let route = route.map_err(|error| AdminError::Internal(error.to_string()))?;
        let context = Context::new_trace();
        let rsp = self
            .broker
            .request_with_timeout(&route, request, &context, IMPORT_STEP_TIMEOUT)
            .await
            .map_err(import_error)?;
        if Retcode(rsp.retcode) == Retcode::ANOTHER_LOGIN {
            return Err(must_be_offline(uid));
        }

        check(rsp.retcode)?;

        match rsp.result {
            SaveResult::WRITTEN => Ok(rsp.stored_data_version),
            SaveResult::STALE => Err(AdminError::BadArgument(
                "The save changed since the export. Pass its current version.".to_owned(),
            )),
            SaveResult::REJECTED => Err(AdminError::BadArgument(
                "The save failed verification, so nothing was written.".to_owned(),
            )),
            other => Err(AdminError::Internal(format!(
                "dbgate answered the import with {other:?}"
            ))),
        }
    }

    async fn hold(&self, scope: &Scope, uid: Uid) -> Result<(), AdminError> {
        let request = HoldLoginsReq {
            uid: uid.0,
            hold_ms: IMPORT_HOLD_MS,
            ..HoldLoginsReq::default()
        };
        let rsp = self
            .ask(node::PLAYER_HOLD.to(scope), &request, "node")
            .await?;

        match Retcode(rsp.retcode) {
            retcode if retcode.is_success() => Ok(()),
            Retcode::ANOTHER_LOGIN => Err(must_be_offline(uid)),
            _ => Err(AdminError::Unavailable("node".to_owned())),
        }
    }
}

/// The first locate and one more after a `NotHere`.
const LOCATE_ATTEMPTS: usize = 2;

const IMPORT_HOLD_MS: u32 = 30_000;

/// How a reply names the sdk: `The SDK server is unavailable. Try again later.`
const SDK: &str = "SDK server";

/// Past the 5 s broker default: a step waits on node's hold, then writes a whole page.
const IMPORT_STEP_TIMEOUT: Duration = Duration::from_secs(30);

/// How long `admin.run` waits on a game, sized for a line that fans out to many players.
pub const RUN_TIMEOUT: Duration = Duration::from_secs(30);

/// dbgate takes 30 at most.
///
/// 16 of the largest sealed blocks stay far under the broker cap.
const IMPORT_PAGE: usize = 16;

/// dbgate's cap on a dead-letter page.
///
/// A limit of 0 asks for it.
const MAX_DEAD_LIST: u32 = 100;

/// `CalendarKind` codes: activity, gacha banner, battle pass season.
const CALENDAR_KINDS: [u32; 3] = [1, 2, 3];

/// Whether a uid's session is kicked once dbgate took the change.
///
/// `After` names the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kick {
    No,
    After(&'static str),
}

#[derive(Default)]
struct GateReport {
    lines: Vec<Text>,
    gates: usize,
    failed: usize,
    /// Failed as unavailable or timed out, so a retry may land.
    unreached: usize,
}

const GM_REASON: u32 = ActionReasonType::GM.0.cast_unsigned();

/// The op's name in audit rows.
pub fn op_name(op: Option<&admin_op::Op>) -> &'static str {
    match op {
        Some(admin_op::Op::GrantItems(_)) => "grant_items",
        Some(admin_op::Op::GrantWeapon(_)) => "grant_weapon",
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
        Some(admin_op::Op::UnlockMap(_)) => "unlock_map",
        Some(admin_op::Op::GrantProduct(_)) => "grant_product",
        Some(admin_op::Op::QuestReport(_)) => "quest_report",
        Some(admin_op::Op::AuditResult(_)) => "audit_result",
        Some(admin_op::Op::ChargeBack(_)) => "charge_back",
        Some(admin_op::Op::AvatarRenameAuditResult(_)) => "avatar_rename_audit_result",
        Some(admin_op::Op::ResetAvatarRename(_)) => "reset_avatar_rename",
        Some(admin_op::Op::Clock(_)) => "clock",
        Some(admin_op::Op::WorldMembers(_)) => "world_members",
        Some(admin_op::Op::TeleportToPlayer(_)) => "teleport_to_player",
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
    PermissionSet::parse(text).map_err(|error| AdminError::typed_set(&error))
}

fn answered(account: Option<AccountInfo>) -> Result<AccountInfo, AdminError> {
    account.ok_or_else(|| {
        AdminError::Internal("the SDK server answered without the account".to_owned())
    })
}

/// The mail multi stores for a `SendMailOp`, and the body of a global mail.
pub fn text_mail(op: &SendMailOp) -> MailBody {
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
        item_limit_type: op.item_limit_type,
        ..MailBody::default()
    }
}

/// `1 player is online.`, `3 players are online.`
fn players_online(total: u32) -> Text {
    let verb = match total {
        1 => " is online.",
        _ => " are online.",
    };

    Text::new()
        .counted(total.into(), "player", "players")
        .plain(verb)
}

fn offline_op(op: offline_op::Op) -> OfflineOp {
    OfflineOp { op: Some(op), ..OfflineOp::default() }
}

fn fresh_request_id() -> u64 {
    rand::random::<u64>().max(1)
}

fn exported_block(block: BlockData) -> ExportedBlock {
    ExportedBlock {
        block_id: block.block_id,
        data_version: block.data_version,
        blob: block.blob,
        ..ExportedBlock::default()
    }
}

fn check_block_ids(blocks: &[ExportedBlock]) -> Result<(), AdminError> {
    let mut seen = HashSet::new();
    for block in blocks {
        if block.block_id == 0 {
            let zero = "The export holds a block with id 0.";
            return Err(AdminError::BadArgument(zero.to_owned()));
        }

        if !seen.insert(block.block_id) {
            let twice = format!("The export holds block {} twice.", block.block_id);
            return Err(AdminError::BadArgument(twice));
        }
    }

    Ok(())
}

fn must_be_offline(uid: Uid) -> AdminError {
    AdminError::BadArgument(format!("Player {uid} must be offline to import a save."))
}

fn dead_missing(uid: Uid, seq: u64) -> AdminError {
    AdminError::NotFound(format!("dead op {seq} for player {uid}"))
}

/// Verb, past, object and version of `op`: `apply`, `applied`, `the remaps for`, `v72`.
fn gate_action(op: &ProtoOp) -> (&'static str, &'static str, &'static str, &str) {
    match op {
        ProtoOp::Remap(remap) => ("apply", "applied", "the remaps for", &remap.version),
        ProtoOp::ClearRemaps(clear) => ("clear", "cleared", "the remaps for", &clear.version),
        ProtoOp::LoadSchema(load) => ("load", "loaded", "the schema for", &load.version),
    }
}

/// A gate's own error is a bare phrase, `no field Foo.bar`, so it joins the sentence.
fn gate_failure(id: u32, verb: &str, what: &str, error: &AdminError) -> String {
    if let AdminError::Rejected(retcode) = error {
        return format!("Gate {id} could not {verb} {what}. The gate refused it ({retcode}).");
    }

    let text = error.to_string();
    match text.starts_with(char::is_lowercase) {
        true => format!(
            "Gate {id} could not {verb} {what}: {}.",
            text.trim_end_matches('.')
        ),
        false => format!("Gate {id} could not {verb} {what}. {text}"),
    }
}

/// A gate's refusal carries its own text.
///
/// One without text names the retcode.
fn gate_answer(retcode: i32, error: String) -> Result<(), AdminError> {
    match Retcode(retcode) {
        retcode if retcode.is_success() => Ok(()),
        retcode if error.is_empty() => Err(AdminError::Rejected(retcode)),
        _ => Err(AdminError::BadArgument(error)),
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
        BrokerError::Timeout { .. } | BrokerError::Remote { status: FailStatus::Unavailable, .. }
    )
}

/// dbgate's own text for a moved block.
///
/// `Unavailable` is node unreachable or a full lane.
fn import_error(error: BrokerError) -> AdminError {
    match error {
        BrokerError::Remote { status: FailStatus::Unavailable, .. } => {
            AdminError::Unavailable("node or dbgate".to_owned())
        }
        BrokerError::Remote { status: FailStatus::Internal, error, .. } => {
            AdminError::Internal(error)
        }
        other => broker_error("dbgate", other),
    }
}

fn signed(subject: &Subject) -> bool {
    let operation = subject.as_str().strip_prefix("global.sdk.");
    operation.is_some_and(|operation| sdk::SIGNED_RPCS.contains(&operation))
}

pub(super) fn broker_error(service: &'static str, error: BrokerError) -> AdminError {
    match error {
        BrokerError::NoResponders { .. } | BrokerError::Closed => {
            AdminError::Unavailable(service.to_owned())
        }
        BrokerError::Timeout { .. } => AdminError::Timeout(service.to_owned()),
        BrokerError::Remote { status: FailStatus::BadRequest, error, .. } => {
            AdminError::BadArgument(error)
        }
        other => AdminError::Internal(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use open_shen_common::proto::{CalendarEntryBin, EntryConditionBin};
    use open_shen_types::{ItemCount, ItemId, UnixMillis};
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
    use tokio::task::JoinHandle;

    use super::*;
    use crate::address::identity::Identity;
    use crate::address::subject::{Delivery, QueueGroup};
    use crate::admin::{
        ADMIN_SENDER, CommandLine, CustomOp, ExportedBlock, GrantProductOp, KickOp, OnlineCountOp,
        ProductKind, QuestReportOp, TeleportOp, TeleportToPlayerOp, UnlockMapOp, plugin_op_name,
    };
    use crate::broker::in_process::InProcessBus;
    use crate::broker::incoming::Service;
    use crate::catalogue::gate;
    use crate::config::{BrokerConfig, DEFAULT_MAX_PAYLOAD};
    use crate::plugin::{MAX_CHANNEL_BYTES, PluginTarget, admin_route};
    use crate::proto::{
        AccountIdReq, AccountRsp, AddOfflineOpRsp, AdminCommandRsp, AdminErrorCode, AdminOp,
        AppendAuditReq, AppendAuditRsp, AuditKind, AuditResult, AvatarRenameAuditResult, BlockData,
        CalendarKeyBin, ChargeBack, CommandInfo, CommandServersRsp, CommandStatus,
        CreateAccountRsp, DeleteDeadOfflineOpReq, DeleteDeadOfflineOpRsp, FieldRemapEntry,
        FindPlayerRsp, GetAccountRsp, HoldLoginsReq, HoldLoginsRsp, ImportBlocksReq,
        ImportPlayerReq, ImportPlayerRsp, KickPlayerRsp, ListApiKeysRsp, ListAuditRsp,
        ListCommandsRsp, ListDeadOfflineOpsRsp, ListOnlineRsp, ListServersRsp, LoadBlocksReq,
        LoadBlocksRsp, LoadPlayerReq, LoadPlayerRsp, LocatePlayersRsp, OnlineCountRsp,
        PluginAdminOp, PluginAdminReq, PluginAdminRsp, PluginMessage, ProtoLoadSchemaReq,
        ProtoLoadSchemaRsp, ProtoRemapReq, ProtoRemapRsp, PutSettingReq, PutSettingRsp,
        RemoveCalendarEntriesRsp, ReplacePermissionsRsp, ResetAvatarRename,
        ResetAvatarRenameReason, RevokeApiKeyRsp, RevokeGlobalMailRsp, RunCommandRsp, SaveResult,
        SendGlobalMailRsp, SendMailRsp, ServerStatus, SetCalendarEntriesRsp, SetPermissionsRsp,
        UidReq, online_count_rsp,
    };
    use crate::wire::operator::OperatorTokenKind;

    const UID: Uid = Uid(100_000_001);
    const QUEUED_GRANT: &str =
        "Player 100000001 is offline, so the items wait for their next login.";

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
        Caller::Console { server: ServerId::new(1).unwrap() }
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
            server: None,
            op: AdminOp { op: Some(op), ..AdminOp::default() },
            line: None,
            language: None,
            grants: None,
        }
    }

    fn give() -> AdminRequest {
        request(admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![ItemCount { item: ItemId(202), count: 1000 }.into()],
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

    fn info(kind: ServiceKind) -> ServerInfo {
        let kind = u32::from(kind as u8);

        ServerInfo { kind, server_id: 1, ..ServerInfo::default() }
    }

    /// Node lists one game, and itself when asked for node servers.
    async fn game_and_node(bus: &InProcessBus) -> UnboundedReceiver<ListServersReq> {
        let answer = |asked: &ListServersReq| {
            let kind = match asked.kind == u32::from(ServiceKind::Node as u8) {
                true => ServiceKind::Node,
                false => ServiceKind::Game,
            };
            ListServersRsp {
                servers: vec![info(kind)],
                ..ListServersRsp::default()
            }
        };
        let node = broker(bus, ServiceKind::Node, 1);

        fake(node, |node| node.route(&node::SERVER_LIST), answer).await
    }

    #[tokio::test]
    async fn a_plugin_call_reaches_node_beside_the_servers_it_lists() {
        let bus = InProcessBus::new();
        let _lists = game_and_node(&bus).await;
        let mut hosts = Vec::new();
        for kind in [ServiceKind::Game, ServiceKind::Node] {
            let host = broker(&bus, kind, 1);
            let route = admin_route(host.scope(), kind, ServerId::new(1).unwrap()).unwrap();
            let listed = |_: &PluginAdminReq| PluginAdminRsp::default();
            hosts.push(fake(host, |_| route, listed).await);
        }

        let asked = router(&bus)
            .plugins(&console(), None, PluginAdminOp::LIST, "")
            .await;

        let answered: Vec<(ServiceKind, bool)> = asked
            .unwrap()
            .iter()
            .map(|server| (server.kind, server.answer.is_ok()))
            .collect();
        assert_eq!(answered.len(), 2);
        assert!(answered.contains(&(ServiceKind::Node, true)));
        assert!(answered.contains(&(ServiceKind::Game, true)));
    }

    #[test]
    fn an_unknown_plugin_op_is_audited_as_unknown() {
        assert_eq!(
            plugin_op_name(PluginAdminOp(9), "greeter"),
            "plugins_op_9 greeter"
        );
    }

    #[tokio::test]
    async fn an_operators_plugin_message_goes_out_as_admin() {
        let bus = InProcessBus::new();
        let _lists = game_and_node(&bus).await;
        let game = broker(&bus, ServiceKind::Game, 1);
        let target = PluginTarget::Instance(ServiceKind::Game, ServerId::new(1).unwrap());
        let route = target.message_route(game.scope()).unwrap();
        let mut heard = game.subscribe(&route, Delivery::Fanout).await.unwrap();
        let message = PluginMessage {
            to_plugin: "greeter".into(),
            from_plugin: "greeter".into(),
            ..PluginMessage::default()
        };

        let sent = router(&bus)
            .send_plugin_message(&console(), None, Some(ServiceKind::Game), message)
            .await;

        assert_eq!(sent.unwrap(), 1);
        assert_eq!(
            heard.next().await.unwrap().message.from_plugin,
            ADMIN_SENDER
        );
    }

    #[tokio::test]
    async fn an_operators_plugin_message_over_the_limits_goes_nowhere() {
        let bus = InProcessBus::new();
        let long = PluginMessage {
            channel: "x".repeat(MAX_CHANNEL_BYTES + 1),
            ..PluginMessage::default()
        };

        let sent = router(&bus)
            .send_plugin_message(&console(), None, None, long)
            .await;

        assert!(matches!(sent, Err(AdminError::BadArgument(_))));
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
    async fn world_members_asks_the_hosting_game_and_reads_one_uid_per_line() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let router = router(&bus);

        let members = tokio::spawn(async move { router.world_members(&console(), UID).await });
        let members_rsp = AdminCommandRsp {
            output: vec!["100000001".to_owned(), "100000002".to_owned()],
            ..AdminCommandRsp::default()
        };
        let asked = answer(&mut game, members_rsp).await;

        assert_eq!(asked.uid, UID.0);
        assert!(matches!(
            asked.op.unwrap().op,
            Some(admin_op::Op::WorldMembers(_))
        ));
        let members = members.await.unwrap();
        assert_eq!(members, Ok(vec![UID, Uid(100_000_002)]));
    }

    #[tokio::test]
    async fn world_members_on_a_game_older_than_the_op_asks_for_an_update() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let router = router(&bus);

        let members = tokio::spawn(async move { router.world_members(&console(), UID).await });
        answer(&mut game, AdminError::WrongServer.to_command_rsp()).await;

        let refused = members.await.unwrap();
        let message = "The game of player 100000001 is too old for @w. Update it, then try again.";
        assert_eq!(refused, Err(AdminError::BadArgument(message.to_owned())));
    }

    #[tokio::test]
    async fn a_teleport_to_a_player_on_a_game_older_than_the_op_asks_for_an_update() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);
        let teleport = TeleportToPlayerOp {
            to_uid: 100_000_002,
            ..TeleportToPlayerOp::default()
        };

        let run = request(admin_op::Op::TeleportToPlayer(teleport));
        let ran = tokio::spawn(async move { router.run(run).await });
        answer(&mut game, AdminError::WrongServer.to_command_rsp()).await;

        let message = "The game server of player 100000001 must be updated before it can teleport \
                       to a player.";
        let refused = ran.await.unwrap();
        assert_eq!(refused, Err(AdminError::BadArgument(message.to_owned())));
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

        let ran = router(&bus).run(give()).await.unwrap();

        assert_eq!(ran.lines, [QUEUED_GRANT]);
        assert_eq!(ran.status, Status::Info);
        let added = adds.recv().await.unwrap();
        assert_eq!(added.uid, UID.0);
        let Some(offline_op::Op::GrantItems(grant)) = added.op.unwrap().op else {
            panic!("multi got another op");
        };

        let item = grant.items[0].clone();
        assert_eq!((item.item, item.count), (202, 1000));
        assert_eq!(grant.reason, GM_REASON);
        assert_eq!(grant.item_limit_type, ItemLimitType::GM.0);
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

            assert_eq!(ran.unwrap().lines, [QUEUED_GRANT], "{unsettled:?}");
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

        assert_eq!(run.await.unwrap().unwrap().lines, [QUEUED_GRANT]);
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
    async fn a_custom_op_keeps_the_status_the_game_answered_with() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let _asked = command_servers(&bus, vec![2]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);
        let warned = AdminCommandRsp {
            status: CommandStatus::WARNING,
            ..output("It is already raining.")
        };

        let run = tokio::spawn(async move { router.run(custom("rain")).await });
        answer(&mut game, warned).await;

        let outcome = run.await.unwrap().unwrap();
        assert_eq!(outcome.status, Status::Warning);
    }

    #[tokio::test]
    async fn a_reply_with_an_error_status_is_audited_as_its_line_not_ok() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let _asked = command_servers(&bus, vec![2]).await;
        let mut game = game(&bus, 2).await;
        let mut audits = answered_audits(&bus).await;
        let router = router(&bus);
        let refused = AdminCommandRsp {
            status: CommandStatus::ERROR,
            ..output("Error: Snow needs a depth above 0.")
        };

        let run = tokio::spawn(async move { router.run(custom("rain")).await });
        answer(&mut game, refused).await;

        let outcome = run.await.unwrap().unwrap();
        assert_eq!(outcome.reply(), Reply::error("Snow needs a depth above 0."));
        let row = audits.recv().await.unwrap().entry.unwrap();
        assert_eq!(row.outcome, "Snow needs a depth above 0.");
    }

    #[tokio::test]
    async fn a_custom_op_for_a_game_without_the_command_is_unknown_command_naming_the_game() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let _asked = command_servers(&bus, vec![1, 3]).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).run(custom("rain")).await;

        let unknown = AdminError::UnknownCommand("Game 2 has no command called rain.".to_owned());
        assert_eq!(ran, Err(unknown));
    }

    #[tokio::test]
    async fn an_op_without_a_target_or_a_variant_is_a_bad_argument() {
        let bus = InProcessBus::new();
        let _audits = answered_audits(&bus).await;
        let untargeted = AdminRequest { target: None, ..give() };
        let empty = AdminRequest { op: AdminOp::default(), ..give() };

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

        let ran = ran.unwrap();
        assert_eq!(ran.lines, ["Kicked player 100000001."]);
        assert_eq!(
            ran.texts(),
            [text!("Kicked player {uid:player}.", uid = UID)]
        );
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
            [
                "3 players are online.",
                "Game 1 has 3 players online and 1 saving."
            ]
        );
    }

    fn nickname(uid: u32, nickname: &str) -> PlayerNickname {
        PlayerNickname {
            uid,
            nickname: nickname.to_owned(),
            ..PlayerNickname::default()
        }
    }

    #[tokio::test]
    async fn list_online_sends_the_prefix_and_keeps_nodes_order() {
        let bus = InProcessBus::new();
        let answer = |_: &ListOnlineReq| ListOnlineRsp {
            players: vec![nickname(7, "lucy"), nickname(9, "Lumine")],
            ..ListOnlineRsp::default()
        };
        let node = broker(&bus, ServiceKind::Node, 1);
        let mut asked = fake(node, |node| node.route(&node::PLAYER_ONLINE), answer).await;

        let listed = router(&bus).list_online(None, "Lu").await;

        assert_eq!(listed, Ok(vec![nickname(7, "lucy"), nickname(9, "Lumine")]));
        assert_eq!(asked.recv().await.unwrap().prefix, "Lu");
    }

    #[tokio::test]
    async fn list_online_maps_a_failed_retcode_to_a_rejection() {
        let bus = InProcessBus::new();
        let answer = |_: &ListOnlineReq| ListOnlineRsp {
            retcode: Retcode::SVR_ERROR.0,
            players: vec![nickname(7, "lucy")],
            ..ListOnlineRsp::default()
        };
        let node = broker(&bus, ServiceKind::Node, 1);
        let _asked = fake(node, |node| node.route(&node::PLAYER_ONLINE), answer).await;

        let listed = router(&bus).list_online(None, "").await;

        assert_eq!(listed, Err(AdminError::Rejected(Retcode::SVR_ERROR)));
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
        let answer = |_: &SendMailReq| SendMailRsp { mail_id: 5, ..SendMailRsp::default() };
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let owner = PartitionMap::new(2.try_into().unwrap()).of_uid(UID);
        let pick = move |multi: &Broker| multi.route_part(&multi::MAIL_SEND, owner.0);
        let mut mails = fake(multi, pick, answer).await;
        let _audits = answered_audits(&bus).await;
        let mail = request(admin_op::Op::SendMail(SendMailOp {
            title: "Hi".to_owned(),
            content: "Welcome".to_owned(),
            sender: "Ops".to_owned(),
            items: vec![ItemCount { item: ItemId(202), count: 10 }.into()],
            expire_days: 7,
            ..SendMailOp::default()
        }));

        let ran = router(&bus).run(mail).await;

        assert_eq!(ran.unwrap().lines, ["Sent mail 5 to player 100000001."]);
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

        let unknown = "No game runs a command called rain.".to_owned();
        assert_eq!(ran, Err(AdminError::UnknownCommand(unknown)));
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
            .set_permissions(&token(), &set("command.*"), change, None)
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
            .set_permissions(&token(), &set("command.give"), change, None)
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
        let change = SetPermissionsReq { account_id: 7, ..SetPermissionsReq::default() };

        let changed = router(&bus)
            .set_permissions(&token(), &set("command.*"), change, None)
            .await;

        assert_eq!(changed, Err(AdminError::PermissionDenied("*".to_owned())));
        assert!(writes.try_recv().is_err());
    }

    #[tokio::test]
    async fn set_permissions_of_an_unknown_account_is_not_found() {
        let bus = InProcessBus::new();
        let _accounts = accounts(&bus, None).await;
        let _audits = answered_audits(&bus).await;
        let change = SetPermissionsReq { account_id: 7, ..SetPermissionsReq::default() };

        let changed = router(&bus)
            .set_permissions(&token(), &set("*"), change, None)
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
    async fn player_status_reports_a_stored_uid_node_lacks_as_offline() {
        const STORED: Uid = Uid(100_000_002);
        const UNKNOWN: Uid = Uid(100_000_003);

        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 1)]).await;
        let answer = |find: &FindPlayerReq| {
            let players = match find.by {
                Some(find_player_req::By::Uid(uid)) if uid == STORED.0 => {
                    vec![PlayerRowSummary { uid, ..PlayerRowSummary::default() }]
                }
                _ => Vec::new(),
            };
            FindPlayerRsp { players, ..FindPlayerRsp::default() }
        };

        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let _finds = fake(dbgate, |dbgate| dbgate.route(&dbgate::PLAYER_FIND), answer).await;
        let _audits = answered_audits(&bus).await;

        let status = router(&bus)
            .player_status(&token(), None, vec![UID, STORED, UNKNOWN])
            .await;

        let offline = PlayerLocation {
            uid: STORED.0,
            presence: PlayerPresence::OFFLINE,
            ..PlayerLocation::default()
        };

        let mut expected = located(PlayerPresence::ONLINE, 1).players;
        expected.push(offline);
        assert_eq!(status.unwrap(), expected);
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
        assert_eq!(
            entry.outcome,
            "Player 100000001 is offline. This command needs an online player."
        );
        assert!(entry.at_ms > 0);
    }

    #[tokio::test]
    async fn a_routed_command_is_audited_by_its_name_with_both_lines() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let mut audits = audits(&bus).await;
        let router = router(&bus);
        let line = CommandLine {
            typed: "/drizzle 30".to_owned(),
            canonical: "rain @100000001 30".to_owned(),
        };
        let rain = AdminRequest { line: Some(line), ..custom("rain") };

        let run = tokio::spawn(async move { router.run(rain).await });
        let append = audits.next().await.unwrap();
        let entry = append.message.entry.clone().unwrap();
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        assert!(run.await.unwrap().is_err());
        assert_eq!(
            (
                entry.op.as_str(),
                entry.line.as_str(),
                entry.canonical_line.as_str()
            ),
            ("rain", "/drizzle 30", "rain @100000001 30")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn run_command_leaves_the_audit_row_to_the_game_it_reaches() {
        let bus = InProcessBus::new();
        let _asked = command_servers(&bus, vec![2]).await;
        let _second = runner(&bus, 2).await;
        let mut audits = audits(&bus).await;

        let ran = router(&bus)
            .run_command(&token(), None, run_line("rain 30", Uid(0)))
            .await;

        assert_eq!(ran.unwrap().lines, ["ran on 2"]);
        let row = tokio::time::timeout(Duration::from_secs(1), audits.next()).await;
        assert!(row.is_err(), "no row of its own");
    }

    #[tokio::test]
    async fn run_command_keeps_the_language_the_sender_named() {
        let bus = InProcessBus::new();
        let _asked = command_servers(&bus, vec![2]).await;
        let mut runs = runner(&bus, 2).await;
        let line = RunCommandReq {
            caller: Some(CallerInfo {
                language: "ja-JP".to_owned(),
                ..CallerInfo::default()
            }),
            ..run_line("rain 30", Uid(0))
        };

        let ran = router(&bus).run_command(&token(), None, line).await;
        let sent = runs.recv().await.unwrap().caller.unwrap();

        assert_eq!(ran.unwrap().lines, ["ran on 2"]);
        assert_eq!(
            (sent.language.as_str(), sent.who),
            ("ja-JP", CallerInfo::from(&token()).who)
        );
    }

    #[tokio::test]
    async fn run_command_audits_a_line_that_reaches_no_game() {
        let bus = InProcessBus::new();
        let _asked = command_servers(&bus, Vec::new()).await;
        let mut audits = audits(&bus).await;
        let router = router(&bus);
        let line = run_line("frobnicate 1", Uid(0));

        let run = tokio::spawn(async move { router.run_command(&token(), None, line).await });
        let append = audits.next().await.unwrap();
        let entry = append.message.entry.clone().unwrap();
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        let unknown =
            AdminError::UnknownCommand("No game runs a command called frobnicate.".to_owned());
        assert_eq!(run.await.unwrap(), Err(unknown));
        assert_eq!(
            (entry.op.as_str(), entry.line.as_str()),
            ("run frobnicate", "frobnicate 1")
        );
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
        assert_eq!(
            entry.outcome,
            "You do not have the permission admin.*, which this request needs."
        );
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

    fn server_info(kind: ServiceKind, id: u32, status: ServerStatus) -> ServerInfo {
        ServerInfo {
            kind: u32::from(kind as u8),
            server_id: id,
            status,
            ..ServerInfo::default()
        }
    }

    /// Answers `server.list` with the servers of the asked kind.
    async fn listed(
        bus: &InProcessBus,
        servers: Vec<ServerInfo>,
    ) -> UnboundedReceiver<ListServersReq> {
        let answer = move |request: &ListServersReq| ListServersRsp {
            servers: servers
                .iter()
                .filter(|server| request.kind == 0 || server.kind == request.kind)
                .cloned()
                .collect(),
            ..ListServersRsp::default()
        };
        let node = broker(bus, ServiceKind::Node, 1);

        fake(node, |node| node.route(&node::SERVER_LIST), answer).await
    }

    /// Answers every kick with `outcome`, and keeps each one.
    async fn kicks(bus: &InProcessBus, outcome: KickOutcome) -> UnboundedReceiver<KickPlayerReq> {
        let answer = move |_: &KickPlayerReq| KickPlayerRsp { outcome, ..KickPlayerRsp::default() };
        let node = broker(bus, ServiceKind::Node, 1);

        fake(node, |node| node.route(&node::PLAYER_KICK), answer).await
    }

    fn quest_report(server: Option<u32>) -> AdminRequest {
        AdminRequest {
            target: None,
            server: server.and_then(ServerId::new),
            ..request(admin_op::Op::QuestReport(QuestReportOp {
                json: true,
                main_id: 353,
                ..QuestReportOp::default()
            }))
        }
    }

    #[tokio::test]
    async fn an_online_unlock_map_goes_to_the_game_holding_the_player() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);
        let unlock = request(admin_op::Op::UnlockMap(UnlockMapOp::default()));

        let run = tokio::spawn(async move { router.run(unlock).await });
        let asked = answer(&mut game, output("unlocked 312 points, 94 areas")).await;

        assert!(matches!(
            asked.op.unwrap().op,
            Some(admin_op::Op::UnlockMap(_))
        ));
        assert_eq!(
            run.await.unwrap().unwrap().lines,
            ["unlocked 312 points, 94 areas"]
        );
    }

    #[tokio::test]
    async fn a_routed_op_carries_the_callers_language() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);
        let unlock = AdminRequest {
            language: Some("CHS".to_owned()),
            ..request(admin_op::Op::UnlockMap(UnlockMapOp::default()))
        };

        let run = tokio::spawn(async move { router.run(unlock).await });
        let asked = answer(&mut game, output("unlocked")).await;

        assert_eq!(asked.caller.unwrap().language, "CHS");
        assert_eq!(run.await.unwrap().unwrap().lines, ["unlocked"]);
    }

    #[tokio::test]
    async fn a_routed_op_carries_the_callers_grants_and_none_when_unsent() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);
        let granted = AdminRequest {
            grants: Some(set("command.give,-command.tp")),
            ..give()
        };

        let routed = router.clone();
        let run = tokio::spawn(async move { routed.run(granted).await });
        let asked = answer(&mut game, output("gave")).await;
        run.await.unwrap().unwrap();
        let run = tokio::spawn(async move { router.run(give()).await });
        let unsent = answer(&mut game, output("gave")).await;
        run.await.unwrap().unwrap();

        let grants = asked.caller.unwrap().grants;
        assert_eq!(grants.as_deref(), Some("-command.tp,command.give"));
        assert_eq!(unsent.caller.unwrap().grants, None);
    }

    #[tokio::test]
    async fn suggestions_come_from_the_targets_game_else_the_lowest_live_one() {
        let bus = InProcessBus::new();
        let games = vec![
            server_info(ServiceKind::Game, 2, ServerStatus::DRAINING),
            server_info(ServiceKind::Game, 3, ServerStatus::LIVE),
        ];
        let _servers = listed(&bus, games).await;
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 4)]).await;
        let mut asked = Vec::new();
        for id in [3, 4] {
            let game = broker(&bus, ServiceKind::Game, id);
            let pick = move |game: &Broker| {
                game.route_to(&game::ADMIN_SUGGEST, ServerId::new(id).unwrap())
            };
            let answer = move |_: &SuggestCommandReq| SuggestCommandRsp {
                hints: vec![format!("game {id}")],
                ..SuggestCommandRsp::default()
            };
            asked.push(fake(game, pick, answer).await);
        }
        let suggest = |target_uid| SuggestCommandReq {
            target_uid,
            line: "gi".to_owned(),
            cursor: 2,
            ..SuggestCommandReq::default()
        };

        let untargeted = router(&bus).suggest(&token(), None, suggest(0)).await;
        let targeted = router(&bus).suggest(&token(), None, suggest(UID.0)).await;

        assert_eq!(untargeted.unwrap().hints, ["game 3"]);
        assert_eq!(targeted.unwrap().hints, ["game 4"]);
        let sent = asked[0].recv().await.unwrap();
        assert_eq!((sent.line.as_str(), sent.cursor), ("gi", 2));
        assert_eq!(Caller::try_from(sent.caller.as_ref().unwrap()), Ok(token()));
    }

    #[tokio::test]
    async fn the_command_table_is_asked_with_its_stock_rows() {
        let bus = InProcessBus::new();
        let give = CommandInfo {
            name: "give".to_owned(),
            stock: true,
            ..CommandInfo::default()
        };
        let answer = move |_: &ListCommandsReq| ListCommandsRsp {
            commands: vec![RegisteredCommand {
                info: Some(give.clone()),
                server_ids: vec![2],
                ..RegisteredCommand::default()
            }],
            ..ListCommandsRsp::default()
        };
        let node = broker(&bus, ServiceKind::Node, 1);
        let mut asked = fake(node, |node| node.route(&node::COMMANDS_LIST), answer).await;

        let listed = router(&bus).commands(None).await.unwrap();

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].info.as_ref().unwrap().name, "give");
        assert!(asked.recv().await.unwrap().stock);
    }

    #[tokio::test]
    async fn an_offline_unlock_map_is_player_offline() {
        let bus = InProcessBus::new();
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = answered_audits(&bus).await;
        let unlock = request(admin_op::Op::UnlockMap(UnlockMapOp::default()));
        let ran = router(&bus).run(unlock).await;
        assert_eq!(ran, Err(AdminError::PlayerOffline(UID)));
    }

    #[tokio::test]
    async fn an_online_recharge_goes_to_the_game_and_an_offline_one_is_player_offline() {
        let bus = InProcessBus::new();
        let located = vec![
            located(PlayerPresence::ONLINE, 2),
            LocatePlayersRsp::default(),
        ];
        let _node = node(&bus, located).await;
        let mut game = game(&bus, 2).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);
        let welkin = || {
            request(admin_op::Op::GrantProduct(GrantProductOp {
                kind: ProductKind::CARD,
                config_id: 101,
                ..GrantProductOp::default()
            }))
        };

        let online = tokio::spawn({
            let router = router.clone();
            async move { router.run(welkin()).await }
        });

        let asked = answer(&mut game, output("granted product 101 to 100000001")).await;
        let offline = router.run(welkin()).await;

        let Some(admin_op::Op::GrantProduct(product)) = asked.op.unwrap().op else {
            panic!("the game was not asked for a product grant");
        };

        assert_eq!((product.kind, product.config_id), (ProductKind::CARD, 101));
        assert_eq!(
            online.await.unwrap().unwrap().lines,
            ["granted product 101 to 100000001"]
        );
        assert_eq!(offline, Err(AdminError::PlayerOffline(UID)));
    }

    #[tokio::test]
    async fn quest_report_goes_to_the_named_game_else_the_lowest_live_one() {
        let bus = InProcessBus::new();
        let games = vec![
            server_info(ServiceKind::Game, 4, ServerStatus::LIVE),
            server_info(ServiceKind::Game, 2, ServerStatus::DRAINING),
            server_info(ServiceKind::Game, 3, ServerStatus::LIVE),
            server_info(ServiceKind::Gate, 1, ServerStatus::LIVE),
        ];
        let _servers = listed(&bus, games).await;
        let mut asked = Vec::new();
        for id in [2, 3, 4] {
            let game = broker(&bus, ServiceKind::Game, id);
            let pick = move |game: &Broker| {
                game.route_to(&game::ADMIN_COMMAND, ServerId::new(id).unwrap())
            };
            let answer = move |_: &AdminCommandReq| output(&format!("report of game {id}"));
            asked.push(fake(game, pick, answer).await);
        }

        let _audits = answered_audits(&bus).await;

        let lowest = router(&bus).run(quest_report(None)).await;
        let named = router(&bus).run(quest_report(Some(4))).await;

        assert_eq!(lowest.unwrap().lines, ["report of game 3"]);
        assert_eq!(named.unwrap().lines, ["report of game 4"]);
        let sent = asked[1].recv().await.unwrap();
        assert_eq!(sent.uid, 0);
        let Some(admin_op::Op::QuestReport(report)) = sent.op.unwrap().op else {
            panic!("the game got another op");
        };

        assert_eq!((report.json, report.main_id), (true, 353));
        assert!(asked[0].try_recv().is_err());
    }

    #[tokio::test]
    async fn audit_result_and_charge_back_are_appended_through_the_uids_partition() {
        let bus = InProcessBus::new();
        let _servers = multi_servers(&bus, 2).await;
        let mut adds = offline_adds(&bus, Retcode::SUCC).await;
        let _audits = answered_audits(&bus).await;
        let verdict = AuditResult {
            kind: AuditKind::NICKNAME,
            content: "Traveler".to_owned(),
            pass: true,
            ..AuditResult::default()
        };

        let charge = ChargeBack {
            currency: 201,
            amount: 100,
            ..ChargeBack::default()
        };

        let audited = router(&bus)
            .run(request(admin_op::Op::AuditResult(verdict.clone())))
            .await;
        let charged = router(&bus)
            .run(request(admin_op::Op::ChargeBack(charge.clone())))
            .await;

        let audited = audited.unwrap();
        assert_eq!(
            audited.lines,
            [
                "Queued change 0 for player 100000001. It applies on their game now, or at their next login."
            ]
        );
        assert_eq!(audited.status, Status::Info);
        assert!(charged.is_ok());
        let first = adds.recv().await.unwrap();
        assert_eq!(first.uid, UID.0);
        assert_ne!(first.request_id, 0);
        assert_eq!(
            first.op.unwrap().op,
            Some(offline_op::Op::AuditResult(verdict))
        );
        let second = adds.recv().await.unwrap();
        assert_eq!(
            second.op.unwrap().op,
            Some(offline_op::Op::ChargeBack(charge))
        );
    }

    #[tokio::test]
    async fn a_rename_verdict_and_a_rename_reset_are_appended_through_the_uids_partition() {
        let bus = InProcessBus::new();
        let _servers = multi_servers(&bus, 2).await;
        let mut adds = offline_adds(&bus, Retcode::SUCC).await;
        let _audits = answered_audits(&bus).await;
        let verdict = AvatarRenameAuditResult {
            rename_id: 1,
            name: "Scara".to_owned(),
            pass: false,
            ..AvatarRenameAuditResult::default()
        };

        let reset = ResetAvatarRename {
            avatar_id: 10_000_075,
            reason: ResetAvatarRenameReason::ACTIVE,
            ..ResetAvatarRename::default()
        };

        let judged = router(&bus)
            .run(request(admin_op::Op::AvatarRenameAuditResult(
                verdict.clone(),
            )))
            .await;
        let cleared = router(&bus)
            .run(request(admin_op::Op::ResetAvatarRename(reset.clone())))
            .await;

        assert!(judged.is_ok() && cleared.is_ok());
        let first = adds.recv().await.unwrap();
        assert_eq!(first.uid, UID.0);
        assert_eq!(
            first.op.unwrap().op,
            Some(offline_op::Op::AvatarRenameAuditResult(verdict))
        );
        let second = adds.recv().await.unwrap();
        assert_eq!(
            second.op.unwrap().op,
            Some(offline_op::Op::ResetAvatarRename(reset))
        );
    }

    #[tokio::test]
    async fn an_account_ban_goes_to_sdk_and_sends_no_kick() {
        let bus = InProcessBus::new();
        let answer = |_: &BanAccountReq| AccountRsp {
            account: Some(account("")),
            ..AccountRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let mut bans = fake(sdk, |sdk| sdk.route(&sdk::ACCOUNT_BAN), answer).await;
        let mut kicks = kicks(&bus, KickOutcome::KICKED).await;
        let _audits = answered_audits(&bus).await;
        let ban = BanAccountReq {
            account_id: 7,
            until_ms: 0,
            reason: "spam".to_owned(),
            ..BanAccountReq::default()
        };

        let banned = router(&bus).ban_account(&token(), ban.clone()).await;

        assert_eq!(banned.unwrap().account_id, 7);
        assert_eq!(bans.recv().await.unwrap(), ban);
        assert!(kicks.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_signed_router_signs_the_signed_sdk_calls_only() {
        let bus = InProcessBus::new();
        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let (signed, mut proofs) = unbounded_channel();
        let mut bans = sdk
            .serve(&sdk.route(&sdk::ACCOUNT_BAN), Delivery::Fanout)
            .await
            .unwrap();
        let mut gets = sdk
            .serve(&sdk.route(&sdk::ACCOUNT_GET), Delivery::Fanout)
            .await
            .unwrap();
        let ban_proofs = signed.clone();
        tokio::spawn(async move {
            while let Some(request) = bans.next().await {
                ban_proofs.send(("ban", request.operator.clone())).unwrap();
                let reply = AccountRsp {
                    account: Some(account("")),
                    ..AccountRsp::default()
                };
                request.reply(&reply).await.unwrap();
            }
        });
        tokio::spawn(async move {
            while let Some(request) = gets.next().await {
                signed.send(("get", request.operator.clone())).unwrap();
                let reply = GetAccountRsp {
                    account: Some(account("")),
                    ..GetAccountRsp::default()
                };
                request.reply(&reply).await.unwrap();
            }
        });
        let _audits = answered_audits(&bus).await;
        let kind = OperatorTokenKind::Operator;
        let key = OperatorKey::from_token(AccountId(7), kind, "Abc123Abc123Abc123Abc123Abc123Ab");
        let router = router(&bus).signed_by(Arc::new(key));

        let ban = BanAccountReq { account_id: 7, ..BanAccountReq::default() };
        router.ban_account(&token(), ban).await.unwrap();
        let get = GetAccountReq {
            key: Some(get_account_req::Key::AccountId(7)),
            ..GetAccountReq::default()
        };
        router.get_account(&token(), get).await.unwrap();

        let (name, proof) = proofs.recv().await.unwrap();
        assert_eq!(name, "ban");
        assert_eq!(proof.unwrap().account, AccountId(7));
        assert!(matches!(proofs.recv().await.unwrap(), ("get", None)));
    }

    #[tokio::test]
    async fn a_failed_ban_is_a_bad_argument_with_its_reason() {
        let bus = InProcessBus::new();
        let answer = |_: &BanAccountReq| AccountRsp {
            retcode: Retcode::FAIL.0,
            reason: "the ban ends in the past".to_owned(),
            ..AccountRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let _bans = fake(sdk, |sdk| sdk.route(&sdk::ACCOUNT_BAN), answer).await;
        let _audits = answered_audits(&bus).await;

        let banned = router(&bus)
            .ban_account(&token(), BanAccountReq::default())
            .await;

        let reason = "the ban ends in the past".to_owned();
        assert_eq!(banned, Err(AdminError::BadArgument(reason)));
    }

    #[tokio::test]
    async fn each_account_standing_change_goes_to_its_sdk_subject() {
        let changes = [
            (StandingChange::Unban, &sdk::ACCOUNT_UNBAN),
            (StandingChange::Delete, &sdk::ACCOUNT_DELETE),
            (StandingChange::Reactivate, &sdk::ACCOUNT_REACTIVATE),
        ];
        for (change, subject) in changes {
            let bus = InProcessBus::new();
            let answer = |_: &AccountIdReq| AccountRsp {
                account: Some(account("")),
                ..AccountRsp::default()
            };

            let sdk = broker(&bus, ServiceKind::Sdk, 1);
            let mut asked = fake(sdk, |sdk| sdk.route(subject), answer).await;
            let _audits = answered_audits(&bus).await;

            let changed = router(&bus)
                .account_standing(&token(), change, AccountId(7))
                .await;

            assert_eq!(changed.unwrap().account_id, 7, "{change:?}");
            assert_eq!(asked.recv().await.unwrap().account_id, 7);
        }
    }

    #[tokio::test]
    async fn a_uid_ban_goes_to_dbgate_then_kicks_through_node() {
        let bus = InProcessBus::new();
        let answer = |request: &BanUidReq| UidStandingRsp {
            banned_until_ms: request.until_ms,
            ..UidStandingRsp::default()
        };

        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let mut bans = fake(dbgate, |dbgate| dbgate.route(&dbgate::PLAYER_BAN), answer).await;
        let mut kicks = kicks(&bus, KickOutcome::KICKED).await;
        let _audits = answered_audits(&bus).await;
        let until_ms = UnixMillis::now().0 + 3_600_000;
        let ban = BanUidReq {
            uid: UID.0,
            until_ms,
            reason: "cheating".to_owned(),
            ..BanUidReq::default()
        };

        let banned = router(&bus).ban_uid(&token(), None, ban.clone()).await;

        assert_eq!(banned.unwrap().banned_until_ms, until_ms);
        assert_eq!(bans.recv().await.unwrap(), ban);
        let kick = kicks.recv().await.unwrap();
        assert_eq!(
            (kick.uid, kick.reason),
            (UID.0, CloseReason::ServerKick.code())
        );
    }

    #[tokio::test]
    async fn a_uid_ban_of_an_offline_player_succeeds() {
        let bus = InProcessBus::new();
        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_BAN);
        let _bans = fake(dbgate, pick, |_| UidStandingRsp::default()).await;
        let _kicks = kicks(&bus, KickOutcome::NOT_ONLINE).await;
        let _audits = answered_audits(&bus).await;
        let ban = BanUidReq { uid: UID.0, ..BanUidReq::default() };

        let banned = router(&bus).ban_uid(&token(), None, ban).await;

        assert!(banned.is_ok(), "{banned:?}");
    }

    #[tokio::test]
    async fn a_uid_ban_that_ends_in_the_past_is_a_bad_argument() {
        let bus = InProcessBus::new();
        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_BAN);
        let mut bans = fake(dbgate, pick, |_| UidStandingRsp::default()).await;
        let _audits = answered_audits(&bus).await;
        let ban = BanUidReq { uid: UID.0, until_ms: 99, ..BanUidReq::default() };

        let banned = router(&bus).ban_uid(&token(), None, ban).await;

        let past = AdminError::BadArgument(
            "The ban ends in the past. Give an end in the future.".to_owned(),
        );
        assert_eq!(banned, Err(past));
        assert!(bans.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_failed_kick_after_a_uid_ban_or_delete_says_the_change_was_stored() {
        let bus = InProcessBus::new();
        let dbgate = || broker(&bus, ServiceKind::Dbgate, 1);
        let ban = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_BAN);
        let _bans = fake(dbgate(), ban, |_| UidStandingRsp::default()).await;
        let delete = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_DELETE);
        let _deletes = fake(dbgate(), delete, |_| UidStandingRsp::default()).await;
        let refused = |_: &KickPlayerReq| KickPlayerRsp {
            retcode: Retcode::FAIL.0,
            ..KickPlayerRsp::default()
        };

        let node = broker(&bus, ServiceKind::Node, 1);
        let _kicks = fake(node, |node| node.route(&node::PLAYER_KICK), refused).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);

        let ban = BanUidReq { uid: UID.0, ..BanUidReq::default() };
        let banned = router.ban_uid(&token(), None, ban).await;
        let delete = StandingChange::Delete;
        let deleted = router.uid_standing(&token(), None, delete, UID).await;

        let kick = AdminError::Rejected(Retcode::FAIL);
        let stored = |done| format!("player {UID} {done}, but the kick failed: {kick}");
        assert_eq!(banned, Err(AdminError::Internal(stored("banned"))));
        assert_eq!(deleted, Err(AdminError::Internal(stored("deleted"))));
    }

    #[tokio::test]
    async fn a_player_delete_kicks_and_an_unban_does_not() {
        let cases = [
            (StandingChange::Delete, &dbgate::PLAYER_DELETE, true),
            (StandingChange::Unban, &dbgate::PLAYER_UNBAN, false),
            (
                StandingChange::Reactivate,
                &dbgate::PLAYER_REACTIVATE,
                false,
            ),
        ];
        for (change, subject, kicked) in cases {
            let bus = InProcessBus::new();
            let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
            let pick = |dbgate: &Broker| dbgate.route(subject);
            let mut asked = fake(dbgate, pick, |_| UidStandingRsp::default()).await;
            let mut kicks = kicks(&bus, KickOutcome::KICKED).await;
            let _audits = answered_audits(&bus).await;

            let changed = router(&bus).uid_standing(&token(), None, change, UID).await;

            assert!(changed.is_ok(), "{change:?}");
            assert_eq!(asked.recv().await.unwrap().uid, UID.0);
            assert_eq!(kicks.try_recv().is_ok(), kicked, "{change:?}");
        }
    }

    #[tokio::test]
    async fn reactivation_after_the_purge_is_not_found() {
        let bus = InProcessBus::new();
        let purged = |_: &AccountIdReq| AccountRsp {
            retcode: Retcode::ACCOUNT_NOT_EXIST.0,
            ..AccountRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let _accounts = fake(sdk, |sdk| sdk.route(&sdk::ACCOUNT_REACTIVATE), purged).await;
        let purged = |_: &UidReq| UidStandingRsp {
            retcode: Retcode::ACCOUNT_NOT_EXIST.0,
            ..UidStandingRsp::default()
        };

        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_REACTIVATE);
        let _uids = fake(dbgate, pick, purged).await;
        let _audits = answered_audits(&bus).await;
        let reactivate = StandingChange::Reactivate;

        let account = router(&bus)
            .account_standing(&token(), reactivate, AccountId(7))
            .await;
        let player = router(&bus)
            .uid_standing(&token(), None, reactivate, UID)
            .await;

        assert_eq!(account, Err(AdminError::NotFound("account 7".to_owned())));
        assert_eq!(
            player,
            Err(AdminError::NotFound("player 100000001".to_owned()))
        );
    }

    #[test]
    fn a_text_mail_keeps_the_ops_item_limit_type() {
        let op = SendMailOp { item_limit_type: 7, ..SendMailOp::default() };

        assert_eq!(text_mail(&op).item_limit_type, 7);
    }

    fn global_mail(created_before_ms: u64) -> SendGlobalMailReq {
        SendGlobalMailReq {
            mail: Some(text_mail(&SendMailOp {
                title: "Patch".to_owned(),
                content: "Compensation".to_owned(),
                ..SendMailOp::default()
            })),
            begin_at_ms: 1_000,
            end_at_ms: 2_000,
            created_before_ms,
            ..SendGlobalMailReq::default()
        }
    }

    fn calendar_entry(kind: u32, begin_ms: u64, end_ms: u64) -> CalendarEntryBin {
        CalendarEntryBin {
            kind,
            id: 5_072_001,
            ref_id: 5072,
            begin_ms,
            end_ms,
            conditions: vec![EntryConditionBin {
                kind: 1,
                params: vec![20],
                ..EntryConditionBin::default()
            }],
            payload: vec![8, 1],
            ..CalendarEntryBin::default()
        }
    }

    /// Answers `activity.calendar.set` on partition 0, and keeps each request.
    async fn calendar_sets(bus: &InProcessBus) -> UnboundedReceiver<SetCalendarEntriesReq> {
        let multi = broker(bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::ACTIVITY_CALENDAR_SET, 0);

        fake(multi, pick, |_| SetCalendarEntriesRsp::default()).await
    }

    #[tokio::test]
    async fn global_mail_and_calendar_entries_go_to_partition_zero() {
        let bus = InProcessBus::new();
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::MAIL_GLOBAL_SEND, 0);
        let answer =
            |_: &SendGlobalMailReq| SendGlobalMailRsp { id: 5, ..SendGlobalMailRsp::default() };
        let mut sends = fake(multi, pick, answer).await;
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::MAIL_GLOBAL_REVOKE, 0);
        let mut revokes = fake(multi, pick, |_| RevokeGlobalMailRsp::default()).await;
        let mut sets = calendar_sets(&bus).await;
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::ACTIVITY_CALENDAR_REMOVE, 0);
        let mut removes = fake(multi, pick, |_| RemoveCalendarEntriesRsp::default()).await;
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);
        let revoke = RevokeGlobalMailReq { id: 5, ..RevokeGlobalMailReq::default() };
        let set = SetCalendarEntriesReq {
            entries: vec![calendar_entry(1, 1_000, 2_000)],
            ..SetCalendarEntriesReq::default()
        };

        let remove = RemoveCalendarEntriesReq {
            keys: vec![CalendarKeyBin {
                kind: 1,
                id: 5_072_001,
                ..CalendarKeyBin::default()
            }],
            ..RemoveCalendarEntriesReq::default()
        };

        let sent = router
            .send_global_mail(&token(), None, global_mail(9))
            .await;
        let revoked = router
            .revoke_global_mail(&token(), None, revoke.clone())
            .await;
        let set_ok = router.set_calendar_entries(&token(), None, set).await;
        let removed = router
            .remove_calendar_entries(&token(), None, remove.clone())
            .await;

        assert_eq!(sent, Ok(5));
        assert_eq!((revoked, set_ok, removed), (Ok(()), Ok(()), Ok(())));
        assert_eq!(sends.recv().await.unwrap(), global_mail(9));
        assert_eq!(revokes.recv().await.unwrap(), revoke);
        assert_eq!(sets.recv().await.unwrap().entries.len(), 1);
        assert_eq!(removes.recv().await.unwrap(), remove);
    }

    #[tokio::test]
    async fn global_mail_without_created_before_gets_the_send_time() {
        let bus = InProcessBus::new();
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::MAIL_GLOBAL_SEND, 0);
        let mut sends = fake(multi, pick, |_| SendGlobalMailRsp::default()).await;
        let _audits = answered_audits(&bus).await;

        let before = UnixMillis::now().0;
        let sent = router(&bus)
            .send_global_mail(&token(), None, global_mail(0))
            .await;
        let after = UnixMillis::now().0;

        assert!(sent.is_ok());
        let created_before = sends.recv().await.unwrap().created_before_ms;
        assert!(
            (before..=after).contains(&created_before),
            "{created_before}"
        );
    }

    #[tokio::test]
    async fn calendar_set_carries_kind_id_ref_window_conditions_and_payload() {
        let bus = InProcessBus::new();
        let mut sets = calendar_sets(&bus).await;
        let _audits = answered_audits(&bus).await;
        let set = SetCalendarEntriesReq {
            entries: vec![calendar_entry(2, 1_000, 2_000)],
            ..SetCalendarEntriesReq::default()
        };

        let ran = router(&bus).set_calendar_entries(&token(), None, set).await;

        assert_eq!(ran, Ok(()));
        let sent = sets.recv().await.unwrap();
        assert_eq!(sent.entries, [calendar_entry(2, 1_000, 2_000)]);
    }

    #[tokio::test]
    async fn a_calendar_entry_with_begin_after_end_is_bad_argument() {
        let bus = InProcessBus::new();
        let mut sets = calendar_sets(&bus).await;
        let _audits = answered_audits(&bus).await;
        for (begin, end) in [(2_000, 1_000), (1_000, 1_000)] {
            let set = SetCalendarEntriesReq {
                entries: vec![calendar_entry(1, 1, 2), calendar_entry(1, begin, end)],
                ..SetCalendarEntriesReq::default()
            };

            let ran = router(&bus).set_calendar_entries(&token(), None, set).await;

            assert!(matches!(ran, Err(AdminError::BadArgument(_))), "{ran:?}");
        }

        assert!(sets.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_unspecified_calendar_kind_is_bad_argument() {
        let bus = InProcessBus::new();
        let mut sets = calendar_sets(&bus).await;
        let _audits = answered_audits(&bus).await;
        for kind in [0, 4] {
            let set = SetCalendarEntriesReq {
                entries: vec![calendar_entry(kind, 1_000, 2_000)],
                ..SetCalendarEntriesReq::default()
            };

            let ran = router(&bus).set_calendar_entries(&token(), None, set).await;

            assert!(matches!(ran, Err(AdminError::BadArgument(_))), "{ran:?}");
        }

        assert!(sets.try_recv().is_err());
    }

    fn charge_back_op() -> OfflineOp {
        OfflineOp {
            op: Some(offline_op::Op::ChargeBack(ChargeBack {
                currency: 201,
                amount: 100,
                ..ChargeBack::default()
            })),
            ..OfflineOp::default()
        }
    }

    fn dead(seq: u64, payload: Vec<u8>) -> DeadOfflineOp {
        DeadOfflineOp {
            uid: UID.0,
            seq,
            kind: 6,
            payload,
            reason: "currency gone".to_owned(),
            replay_request: 77,
            ..DeadOfflineOp::default()
        }
    }

    /// Answers every dead-letter list with `rows`, and keeps each request.
    async fn dead_rows(
        bus: &InProcessBus,
        rows: Vec<DeadOfflineOp>,
    ) -> UnboundedReceiver<ListDeadOfflineOpsReq> {
        let answer = move |_: &ListDeadOfflineOpsReq| ListDeadOfflineOpsRsp {
            ops: rows.clone(),
            ..ListDeadOfflineOpsRsp::default()
        };
        let dbgate = broker(bus, ServiceKind::Dbgate, 1);
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::OFFLINE_OP_DEAD_LIST);

        fake(dbgate, pick, answer).await
    }

    /// Answers every dead-letter delete with `deleted`, and keeps each request.
    async fn dead_deletes(
        bus: &InProcessBus,
        deleted: bool,
        events: Option<UnboundedSender<&'static str>>,
    ) -> UnboundedReceiver<DeleteDeadOfflineOpReq> {
        let answer = move |_: &DeleteDeadOfflineOpReq| {
            if let Some(events) = &events {
                events.send("delete").unwrap();
            }
            DeleteDeadOfflineOpRsp { deleted, ..DeleteDeadOfflineOpRsp::default() }
        };

        let dbgate = broker(bus, ServiceKind::Dbgate, 1);
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::OFFLINE_OP_DEAD_DELETE);

        fake(dbgate, pick, answer).await
    }

    #[tokio::test]
    async fn list_dead_ops_passes_the_filter_and_cursor() {
        let bus = InProcessBus::new();
        let mut lists = dead_rows(&bus, vec![dead(4, Vec::new())]).await;
        let _audits = answered_audits(&bus).await;
        let list = ListDeadOfflineOpsReq {
            uid: UID.0,
            after_uid: UID.0,
            after_seq: 3,
            limit: 20,
            ..ListDeadOfflineOpsReq::default()
        };

        let listed = router(&bus)
            .list_dead_ops(&token(), None, list.clone())
            .await;

        assert_eq!(listed.unwrap()[0].seq, 4);
        assert_eq!(lists.recv().await.unwrap(), list);
    }

    #[tokio::test]
    async fn a_dead_list_without_a_limit_asks_for_the_most_dbgate_lists() {
        let bus = InProcessBus::new();
        let mut lists = dead_rows(&bus, Vec::new()).await;
        let _audits = answered_audits(&bus).await;

        let listed = router(&bus)
            .list_dead_ops(&token(), None, ListDeadOfflineOpsReq::default())
            .await;

        assert!(listed.is_ok(), "{listed:?}");
        assert_eq!(lists.recv().await.unwrap().limit, 100);
    }

    #[tokio::test]
    async fn dead_show_prints_the_payload_as_json() {
        let bus = InProcessBus::new();
        let rows = vec![dead(4, charge_back_op().encode_to_vec())];
        let mut lists = dead_rows(&bus, rows).await;
        let _audits = answered_audits(&bus).await;

        let shown = router(&bus).show_dead_op(&token(), None, UID, 4).await;

        assert_eq!(shown.unwrap(), charge_back_op().to_json());
        let read = lists.recv().await.unwrap();
        assert_eq!((read.uid, read.after_uid), (UID.0, UID.0));
        assert_eq!((read.after_seq, read.limit), (3, 1));
    }

    #[tokio::test]
    async fn a_dead_payload_that_does_not_decode_shows_as_base64() {
        let bus = InProcessBus::new();
        let _lists = dead_rows(&bus, vec![dead(4, vec![0xff])]).await;
        let _audits = answered_audits(&bus).await;

        let shown = router(&bus)
            .show_dead_op(&token(), None, UID, 4)
            .await
            .unwrap();

        assert!(shown.starts_with("/w== "), "{shown}");
    }

    #[tokio::test]
    async fn dead_show_of_a_missing_row_is_not_found() {
        for rows in [Vec::new(), vec![dead(5, Vec::new())]] {
            let bus = InProcessBus::new();
            let _lists = dead_rows(&bus, rows).await;
            let _audits = answered_audits(&bus).await;

            let shown = router(&bus).show_dead_op(&token(), None, UID, 4).await;

            let missing = AdminError::NotFound("dead op 4 for player 100000001".to_owned());
            assert_eq!(shown, Err(missing));
        }
    }

    #[tokio::test]
    async fn dead_replay_adds_with_the_replay_request_then_deletes() {
        let bus = InProcessBus::new();
        let _lists = dead_rows(&bus, vec![dead(4, charge_back_op().encode_to_vec())]).await;
        let _servers = multi_servers(&bus, 2).await;
        let (events, mut order) = unbounded_channel();
        let added = events.clone();
        let answer = move |_: &AddOfflineOpReq| {
            added.send("add").unwrap();
            AddOfflineOpRsp { seq: 12, ..AddOfflineOpRsp::default() }
        };

        let multi = broker(&bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::OFFLINE_OP_ADD, owner().0);
        let mut adds = fake(multi, pick, answer).await;
        let mut deletes = dead_deletes(&bus, true, Some(events)).await;
        let _audits = answered_audits(&bus).await;

        let replayed = router(&bus).replay_dead_op(&token(), None, UID, 4).await;

        assert_eq!(replayed, Ok((12, false)));
        let add = adds.recv().await.unwrap();
        assert_eq!((add.uid, add.request_id), (UID.0, 77));
        assert_eq!(add.op, Some(charge_back_op()));
        let delete = deletes.recv().await.unwrap();
        assert_eq!((delete.uid, delete.seq), (UID.0, 4));
        assert_eq!(order.recv().await, Some("add"));
        assert_eq!(order.recv().await, Some("delete"));
    }

    #[tokio::test]
    async fn a_retried_dead_replay_appends_once() {
        let bus = InProcessBus::new();
        let _lists = dead_rows(&bus, vec![dead(4, charge_back_op().encode_to_vec())]).await;
        let _servers = multi_servers(&bus, 2).await;
        let added = Arc::new(AtomicUsize::new(0));
        let answer = move |_: &AddOfflineOpReq| AddOfflineOpRsp {
            seq: 12,
            duplicate: added.fetch_add(1, Ordering::Relaxed) > 0,
            ..AddOfflineOpRsp::default()
        };

        let multi = broker(&bus, ServiceKind::Multi, 1);
        let pick = |multi: &Broker| multi.route_part(&multi::OFFLINE_OP_ADD, owner().0);
        let mut adds = fake(multi, pick, answer).await;
        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let route = dbgate.route(&dbgate::OFFLINE_OP_DEAD_DELETE);
        let mut deletes = dbgate.serve(&route, Delivery::Fanout).await.unwrap();
        let _audits = answered_audits(&bus).await;
        let router = router(&bus);

        let deleting = tokio::spawn(async move {
            let lost = deletes.next().await.unwrap();
            lost.fail(FailStatus::Internal, "lost").await.unwrap();
            let second = deletes.next().await.unwrap();
            let rsp = DeleteDeadOfflineOpRsp { deleted: true, ..DeleteDeadOfflineOpRsp::default() };
            second.reply(&rsp).await.unwrap();
        });

        let first = router.replay_dead_op(&token(), None, UID, 4).await;
        let second = router.replay_dead_op(&token(), None, UID, 4).await;
        deleting.await.unwrap();

        assert!(first.is_err());
        assert_eq!(second, Ok((12, true)));
        let ids = [adds.recv().await.unwrap(), adds.recv().await.unwrap()];
        assert_eq!(ids.map(|add| add.request_id), [77, 77]);
    }

    #[tokio::test]
    async fn a_dead_payload_that_does_not_decode_is_not_replayed() {
        let bus = InProcessBus::new();
        let _lists = dead_rows(&bus, vec![dead(4, vec![0xff])]).await;
        let mut deletes = dead_deletes(&bus, true, None).await;
        let _audits = answered_audits(&bus).await;

        let replayed = router(&bus).replay_dead_op(&token(), None, UID, 4).await;

        let refused = "Dead op 4 for player 100000001 does not decode, so it cannot be replayed. \
                       Discard it with offline-op dead discard 100000001 4."
            .to_owned();
        assert_eq!(replayed, Err(AdminError::BadArgument(refused)));
        assert!(deletes.try_recv().is_err());
    }

    #[tokio::test]
    async fn dead_discard_deletes_only() {
        let bus = InProcessBus::new();
        let mut deletes = dead_deletes(&bus, true, None).await;
        let _audits = answered_audits(&bus).await;

        let discarded = router(&bus).discard_dead_op(&token(), None, UID, 4).await;

        assert_eq!(discarded, Ok(()));
        let delete = deletes.recv().await.unwrap();
        assert_eq!((delete.uid, delete.seq), (UID.0, 4));

        let bus = InProcessBus::new();
        let _deletes = dead_deletes(&bus, false, None).await;
        let _audits = answered_audits(&bus).await;
        let discarded = router(&bus).discard_dead_op(&token(), None, UID, 4).await;
        let missing = AdminError::NotFound("dead op 4 for player 100000001".to_owned());
        assert_eq!(discarded, Err(missing));
    }

    /// Answers `proto.remap` on gate `id` with `error` as a failure, or success when empty.
    async fn remapper(
        bus: &InProcessBus,
        id: u32,
        error: &str,
    ) -> UnboundedReceiver<ProtoRemapReq> {
        let error = error.to_owned();
        let answer = move |_: &ProtoRemapReq| ProtoRemapRsp {
            retcode: if error.is_empty() { 0 } else { Retcode::FAIL.0 },
            error: error.clone(),
            ..ProtoRemapRsp::default()
        };

        let gate = broker(bus, ServiceKind::Gate, id);
        let pick =
            move |gate: &Broker| gate.route_to(&gate::PROTO_REMAP, ServerId::new(id).unwrap());

        fake(gate, pick, answer).await
    }

    fn remap() -> ProtoOp {
        ProtoOp::Remap(ProtoRemapReq {
            version: "v72".to_owned(),
            entries: vec![FieldRemapEntry {
                message: "SceneEntityInfo".to_owned(),
                field: "entity_id".to_owned(),
                number: 9,
                ..FieldRemapEntry::default()
            }],
            ..ProtoRemapReq::default()
        })
    }

    #[tokio::test]
    async fn proto_remap_reaches_every_live_gate_and_reports_each() {
        let bus = InProcessBus::new();
        let servers = vec![
            server_info(ServiceKind::Gate, 2, ServerStatus::LIVE),
            server_info(ServiceKind::Game, 5, ServerStatus::LIVE),
            server_info(ServiceKind::Gate, 1, ServerStatus::LIVE),
        ];
        let mut lists = listed(&bus, servers).await;
        let mut first = remapper(&bus, 1, "").await;
        let mut second = remapper(&bus, 2, "").await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus)
            .proto_op(&token(), None, remap(), None)
            .await
            .unwrap();

        assert_eq!(
            ran.lines,
            [
                "Gate 1 applied the remaps for v72.",
                "Gate 2 applied the remaps for v72."
            ]
        );
        assert_eq!(
            ran.texts()[0],
            text!(
                "Gate {id:value} applied the remaps for {v:value}.",
                id = 1,
                v = "v72"
            )
        );
        assert_eq!(
            lists.recv().await.unwrap().kind,
            u32::from(ServiceKind::Gate as u8)
        );
        let ProtoOp::Remap(sent) = remap() else {
            unreachable!()
        };

        assert_eq!(first.recv().await.unwrap(), sent);
        assert_eq!(second.recv().await.unwrap(), sent);
    }

    #[tokio::test]
    async fn a_schema_load_lists_each_gates_warnings_under_it() {
        let bus = InProcessBus::new();
        let servers = vec![server_info(ServiceKind::Gate, 1, ServerStatus::LIVE)];
        let _lists = listed(&bus, servers).await;
        let answer = |_: &ProtoLoadSchemaReq| ProtoLoadSchemaRsp {
            warnings: vec!["Foo.bar has no number".to_owned()],
            ..ProtoLoadSchemaRsp::default()
        };

        let gate = broker(&bus, ServiceKind::Gate, 1);
        let pick =
            |gate: &Broker| gate.route_to(&gate::PROTO_LOAD_SCHEMA, ServerId::new(1).unwrap());
        let _loads = fake(gate, pick, answer).await;
        let _audits = answered_audits(&bus).await;
        let load = ProtoOp::LoadSchema(ProtoLoadSchemaReq {
            version: "v72".to_owned(),
            dir: "/schemas/v72".to_owned(),
            ..ProtoLoadSchemaReq::default()
        });

        let ran = router(&bus).proto_op(&token(), None, load, None).await;

        assert_eq!(
            ran.unwrap().lines,
            [
                "Gate 1 loaded the schema for v72.",
                "  Foo.bar has no number"
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_failing_gate_does_not_stop_the_remap_on_the_others() {
        let bus = InProcessBus::new();
        let servers = vec![
            server_info(ServiceKind::Gate, 1, ServerStatus::LIVE),
            server_info(ServiceKind::Gate, 2, ServerStatus::LIVE),
            server_info(ServiceKind::Gate, 3, ServerStatus::DRAINING),
        ];
        let _lists = listed(&bus, servers).await;
        let _first = remapper(&bus, 1, "no field SceneEntityInfo.entity_id").await;
        let mut third = remapper(&bus, 3, "").await;
        let mut audits = audits(&bus).await;
        let router = router(&bus);

        let run = tokio::spawn(async move { router.proto_op(&token(), None, remap(), None).await });
        let append = audits.next().await.unwrap();
        let outcome = append.message.entry.clone().unwrap().outcome;
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        let ran = run.await.unwrap().unwrap();
        assert_eq!(ran.status, Status::Warning);
        assert_eq!(
            ran.lines,
            [
                "Gate 1 could not apply the remaps for v72: no field SceneEntityInfo.entity_id.",
                "Gate 2 could not apply the remaps for v72. The gate is unavailable. Try again \
                 later.",
                "Gate 3 applied the remaps for v72."
            ]
        );
        assert!(third.recv().await.is_some());
        assert_eq!(outcome, "2 of 3 gates failed");
    }

    #[test]
    fn a_gate_refusal_without_text_names_the_gate_not_the_game() {
        let refused = AdminError::Rejected(Retcode::FAIL);

        assert_eq!(
            gate_failure(3, "apply", "the remaps for v72", &refused),
            "Gate 3 could not apply the remaps for v72. The gate refused it (retcode -1, RET_FAIL)."
        );
    }

    #[tokio::test]
    async fn a_proto_op_typed_as_a_command_is_audited_with_both_lines() {
        let bus = InProcessBus::new();
        let servers = vec![server_info(ServiceKind::Gate, 1, ServerStatus::LIVE)];
        let _lists = listed(&bus, servers).await;
        let _gate = remapper(&bus, 1, "").await;
        let mut audits = audits(&bus).await;
        let router = router(&bus);
        let line = CommandLine {
            typed: "PROTO remap v72 SceneEntityInfo.entity_id=9".to_owned(),
            canonical: "proto remap v72 SceneEntityInfo.entity_id=9".to_owned(),
        };

        let run =
            tokio::spawn(async move { router.proto_op(&token(), None, remap(), Some(line)).await });
        let append = audits.next().await.unwrap();
        let entry = append.message.entry.clone().unwrap();
        append.reply(&AppendAuditRsp::default()).await.unwrap();

        assert!(run.await.unwrap().is_ok());
        assert_eq!(
            (
                entry.op.as_str(),
                entry.line.as_str(),
                entry.canonical_line.as_str()
            ),
            (
                "proto_remap v72",
                "PROTO remap v72 SceneEntityInfo.entity_id=9",
                "proto remap v72 SceneEntityInfo.entity_id=9"
            )
        );
    }

    #[tokio::test]
    async fn a_proto_op_no_gate_took_is_an_error_naming_each_gate() {
        let bus = InProcessBus::new();
        let servers = vec![
            server_info(ServiceKind::Gate, 1, ServerStatus::LIVE),
            server_info(ServiceKind::Gate, 2, ServerStatus::LIVE),
        ];
        let _lists = listed(&bus, servers).await;
        let _first = remapper(&bus, 1, "no field SceneEntityInfo.entity_id").await;
        let _second = remapper(&bus, 2, "no field SceneEntityInfo.entity_id").await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).proto_op(&token(), None, remap(), None).await;

        let lines = "Gate 1 could not apply the remaps for v72: no field \
                     SceneEntityInfo.entity_id. Gate 2 could not apply the remaps for v72: no \
                     field SceneEntityInfo.entity_id.";
        assert_eq!(ran, Err(AdminError::BadArgument(lines.to_owned())));
    }

    #[tokio::test(start_paused = true)]
    async fn a_proto_op_no_gate_answered_is_unavailable() {
        let bus = InProcessBus::new();
        let servers = vec![
            server_info(ServiceKind::Gate, 1, ServerStatus::LIVE),
            server_info(ServiceKind::Gate, 2, ServerStatus::LIVE),
        ];
        let _lists = listed(&bus, servers).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).proto_op(&token(), None, remap(), None).await;

        assert_eq!(ran, Err(AdminError::Unavailable("gate".to_owned())));
    }

    #[tokio::test]
    async fn a_region_without_gates_is_unavailable_for_a_proto_op() {
        let bus = InProcessBus::new();
        let _lists = listed(&bus, Vec::new()).await;
        let _audits = answered_audits(&bus).await;

        let ran = router(&bus).proto_op(&token(), None, remap(), None).await;

        assert_eq!(ran, Err(AdminError::Unavailable("gate".to_owned())));
    }

    fn window() -> StopServerWindow {
        StopServerWindow {
            begin_unix_secs: 1_800_000_000,
            end_unix_secs: 1_800_003_600,
            url: "https://status.example".to_owned(),
            message: "Patch 7.2".to_owned(),
            allow_ips: vec!["10.0.0.1".parse().unwrap()],
        }
    }

    async fn setting_puts(bus: &InProcessBus) -> UnboundedReceiver<PutSettingReq> {
        let sdk = broker(bus, ServiceKind::Sdk, 1);
        fake(
            sdk,
            |sdk| sdk.route(&sdk::SETTING_PUT),
            |_| PutSettingRsp::default(),
        )
        .await
    }

    #[tokio::test]
    async fn set_maintenance_puts_the_window_under_the_region_key() {
        let bus = InProcessBus::new();
        let mut puts = setting_puts(&bus).await;
        let _audits = answered_audits(&bus).await;
        let east = Region::new("east").unwrap();

        let set = router(&bus)
            .set_maintenance(&token(), east, Some(window()))
            .await;

        assert_eq!(set, Ok(()));
        let put = puts.recv().await.unwrap();
        assert_eq!(put.key, "maintenance/east");
        assert_eq!(put.updated_by, "token ops");
        let stored: StopServerWindow = serde_json::from_str(&put.value_json).unwrap();
        assert_eq!(stored, window());
    }

    #[tokio::test]
    async fn clear_maintenance_puts_an_empty_value() {
        let bus = InProcessBus::new();
        let mut puts = setting_puts(&bus).await;
        let _audits = answered_audits(&bus).await;
        let east = Region::new("east").unwrap();

        let cleared = router(&bus).set_maintenance(&token(), east, None).await;

        assert_eq!(cleared, Ok(()));
        let put = puts.recv().await.unwrap();
        assert_eq!(
            (put.key.as_str(), put.value_json.as_str()),
            ("maintenance/east", "")
        );
    }

    #[tokio::test]
    async fn a_maintenance_window_that_ends_before_it_begins_is_bad_argument() {
        let bus = InProcessBus::new();
        let mut puts = setting_puts(&bus).await;
        let _audits = answered_audits(&bus).await;
        let backwards = StopServerWindow { end_unix_secs: 1_700_000_000, ..window() };

        let set = router(&bus)
            .set_maintenance(&token(), Region::new("east").unwrap(), Some(backwards))
            .await;

        assert!(matches!(set, Err(AdminError::BadArgument(_))), "{set:?}");
        assert!(puts.try_recv().is_err());
    }

    const API_KEY: &str = "osk_0123456789abcdefghij0123456789ABCDEFGHIJ";

    fn api_key_info(name: &str) -> ApiKeyInfo {
        ApiKeyInfo {
            name: name.to_owned(),
            created_at_ms: 5,
            created_by: "ops".to_owned(),
            ..ApiKeyInfo::default()
        }
    }

    #[tokio::test]
    async fn create_api_key_sends_the_tokens_name_and_audits_without_the_key() {
        let bus = InProcessBus::new();
        let answer = |request: &CreateApiKeyReq| CreateApiKeyRsp {
            info: Some(api_key_info(&request.name)),
            key: API_KEY.to_owned(),
            ..CreateApiKeyRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let mut creates = fake(sdk, |sdk| sdk.route(&sdk::API_KEY_CREATE), answer).await;
        let mut audits = answered_audits(&bus).await;

        let created = router(&bus).create_api_key(&token(), "site").await.unwrap();

        assert_eq!(created.key, API_KEY);
        let asked = creates.recv().await.unwrap();
        assert_eq!(
            (asked.name.as_str(), asked.created_by.as_str()),
            ("site", "ops")
        );
        let row = audits.recv().await.unwrap().entry.unwrap();
        assert_eq!(
            (row.caller.as_str(), row.op.as_str(), row.outcome.as_str()),
            ("token ops", "create_api_key site", "ok")
        );
        assert!(!format!("{row:?}").contains(API_KEY));
    }

    #[tokio::test]
    async fn a_refused_api_key_name_is_a_bad_argument_with_sdks_reason() {
        let bus = InProcessBus::new();
        let answer = |_: &CreateApiKeyReq| CreateApiKeyRsp {
            retcode: Retcode::FAIL.0,
            reason: "An API key named site already exists.".to_owned(),
            ..CreateApiKeyRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let _creates = fake(sdk, |sdk| sdk.route(&sdk::API_KEY_CREATE), answer).await;
        let _audits = answered_audits(&bus).await;

        let created = router(&bus).create_api_key(&token(), "site").await;

        let reason = "An API key named site already exists.".to_owned();
        assert_eq!(created, Err(AdminError::BadArgument(reason)));
    }

    #[tokio::test]
    async fn list_api_keys_returns_sdks_keys_and_is_audited() {
        let bus = InProcessBus::new();
        let answer = |_: &ListApiKeysReq| ListApiKeysRsp {
            keys: vec![api_key_info("site")],
            ..ListApiKeysRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let _lists = fake(sdk, |sdk| sdk.route(&sdk::API_KEY_LIST), answer).await;
        let mut audits = answered_audits(&bus).await;

        let keys = router(&bus).list_api_keys(&token()).await;

        assert_eq!(keys, Ok(vec![api_key_info("site")]));
        let row = audits.recv().await.unwrap().entry.unwrap();
        assert_eq!(row.op, "list_api_keys");
    }

    #[tokio::test]
    async fn revoking_an_api_key_no_key_has_the_name_of_is_not_found() {
        let bus = InProcessBus::new();
        let answer = |request: &RevokeApiKeyReq| RevokeApiKeyRsp {
            revoked: request.name == "site",
            ..RevokeApiKeyRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let mut revokes = fake(sdk, |sdk| sdk.route(&sdk::API_KEY_REVOKE), answer).await;
        let mut audits = answered_audits(&bus).await;
        let router = router(&bus);

        let revoked = router.revoke_api_key(&token(), "site").await;
        let missing = router.revoke_api_key(&token(), "other").await;

        assert_eq!(revoked, Ok(()));
        assert_eq!(revokes.recv().await.unwrap().name, "site");
        let missing_text = "API key named other".to_owned();
        assert_eq!(missing, Err(AdminError::NotFound(missing_text)));
        let row = audits.recv().await.unwrap().entry.unwrap();
        assert_eq!(
            (row.op.as_str(), row.outcome.as_str()),
            ("revoke_api_key site", "ok")
        );
        let row = audits.recv().await.unwrap().entry.unwrap();
        assert_eq!(row.outcome, "There is no API key named other.");
    }

    #[tokio::test]
    async fn list_audit_passes_the_filter_to_sdk() {
        let bus = InProcessBus::new();
        let answer = |_: &ListAuditReq| ListAuditRsp {
            entries: vec![AuditEntry {
                id: 3,
                op: "kick".to_owned(),
                ..AuditEntry::default()
            }],
            ..ListAuditRsp::default()
        };

        let sdk = broker(&bus, ServiceKind::Sdk, 1);
        let mut lists = fake(sdk, |sdk| sdk.route(&sdk::AUDIT_LIST), answer).await;
        let _audits = answered_audits(&bus).await;
        let filter = ListAuditReq {
            since_ms: 1,
            until_ms: 2,
            caller: "token ops".to_owned(),
            target_uid: UID.0,
            limit: 10,
            ..ListAuditReq::default()
        };

        let rows = router(&bus).list_audit(&token(), filter.clone()).await;

        assert_eq!(rows.unwrap()[0].op, "kick");
        assert_eq!(lists.recv().await.unwrap(), filter);
    }

    async fn replacements(bus: &InProcessBus) -> UnboundedReceiver<ReplacePermissionsReq> {
        let answer = |_: &ReplacePermissionsReq| ReplacePermissionsRsp {
            changed: 3,
            ..ReplacePermissionsRsp::default()
        };
        let sdk = broker(bus, ServiceKind::Sdk, 1);

        fake(
            sdk,
            |sdk| sdk.route(&sdk::ACCOUNT_REPLACE_PERMISSIONS),
            answer,
        )
        .await
    }

    fn replace(from: &str, to: &str) -> ReplacePermissionsReq {
        ReplacePermissionsReq {
            from: from.to_owned(),
            to: to.to_owned(),
            ..ReplacePermissionsReq::default()
        }
    }

    #[tokio::test]
    async fn replace_permissions_sends_both_sets_and_returns_the_count() {
        let bus = InProcessBus::new();
        let mut sent = replacements(&bus).await;
        let _audits = answered_audits(&bus).await;

        let changed = router(&bus)
            .replace_permissions(
                &token(),
                &set("*"),
                replace("command.give", "command.tp, command.give"),
                None,
            )
            .await;

        assert_eq!(changed, Ok(3));
        let request = sent.recv().await.unwrap();
        assert_eq!(request, replace("command.give", "command.give,command.tp"));
    }

    #[tokio::test]
    async fn replace_permissions_is_refused_when_the_caller_does_not_cover_the_new_set() {
        let bus = InProcessBus::new();
        let mut sent = replacements(&bus).await;
        let _audits = answered_audits(&bus).await;

        let changed = router(&bus)
            .replace_permissions(
                &token(),
                &set("command.give"),
                replace("command.give", "command.*"),
                None,
            )
            .await;

        assert_eq!(
            changed,
            Err(AdminError::PermissionDenied("command.*".to_owned()))
        );
        assert!(sent.try_recv().is_err());
    }

    #[tokio::test]
    async fn replace_permissions_is_refused_when_the_caller_does_not_cover_from() {
        let bus = InProcessBus::new();
        let mut sent = replacements(&bus).await;
        let _audits = answered_audits(&bus).await;

        let changed = router(&bus)
            .replace_permissions(&token(), &set("command.*"), replace("admin.*", ""), None)
            .await;

        assert_eq!(
            changed,
            Err(AdminError::PermissionDenied("admin.*".to_owned()))
        );
        assert!(sent.try_recv().is_err());
    }

    fn block(block_id: u32, data_version: u32) -> BlockData {
        BlockData {
            block_id,
            data_version,
            blob: block_id.to_le_bytes().to_vec(),
            ..BlockData::default()
        }
    }

    fn exported(uid: Uid, block_ids: impl IntoIterator<Item = u32>) -> ExportedPlayer {
        let blocks = block_ids.into_iter().map(|block_id| ExportedBlock {
            block_id,
            data_version: 9,
            blob: block_id.to_le_bytes().to_vec(),
            ..ExportedBlock::default()
        });
        ExportedPlayer {
            uid: uid.0,
            data_version: 4,
            nickname: "Traveler".to_owned(),
            level: 60,
            player_blob: vec![1, 2, 3],
            blocks: blocks.collect(),
            ..ExportedPlayer::default()
        }
    }

    /// What an import asked dbgate and node.
    struct Stored {
        holds: UnboundedReceiver<HoldLoginsReq>,
        begins: UnboundedReceiver<ImportPlayerReq>,
        pages: UnboundedReceiver<ImportBlocksReq>,
        commits: UnboundedReceiver<ImportPlayerReq>,
    }

    /// A stored player whose import begin answers `result`.
    ///
    /// Pages and the commit are written.
    async fn stored(bus: &InProcessBus, result: SaveResult) -> Stored {
        stored_held(bus, result, Retcode::SUCC).await
    }

    /// Like `stored`, with node answering the hold with `hold`.
    async fn stored_held(bus: &InProcessBus, result: SaveResult, hold: Retcode) -> Stored {
        stored_paged(bus, result, hold, |_| SaveResult::WRITTEN).await
    }

    /// Like `stored_held`, with each block page answered by `page`.
    async fn stored_paged(
        bus: &InProcessBus,
        result: SaveResult,
        hold: Retcode,
        page: fn(&ImportBlocksReq) -> SaveResult,
    ) -> Stored {
        let dbgate = || broker(bus, ServiceKind::Dbgate, 1);
        let begin =
            move |_: &ImportPlayerReq| ImportPlayerRsp { result, ..ImportPlayerRsp::default() };
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_IMPORT_BEGIN);
        let begins = fake(dbgate(), pick, begin).await;
        let page = move |request: &ImportBlocksReq| ImportPlayerRsp {
            result: page(request),
            ..ImportPlayerRsp::default()
        };

        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_IMPORT_BLOCKS);
        let pages = fake(dbgate(), pick, page).await;
        let commit = |request: &ImportPlayerReq| ImportPlayerRsp {
            result: SaveResult::WRITTEN,
            stored_data_version: request.expected_data_version + 1,
            ..ImportPlayerRsp::default()
        };

        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_IMPORT_COMMIT);
        let commits = fake(dbgate(), pick, commit).await;
        let node = broker(bus, ServiceKind::Node, 1);
        let held =
            move |_: &HoldLoginsReq| HoldLoginsRsp { retcode: hold.0, ..HoldLoginsRsp::default() };
        let holds = fake(node, |node| node.route(&node::PLAYER_HOLD), held).await;

        Stored { holds, begins, pages, commits }
    }

    async fn failing<Q>(
        bus: &InProcessBus,
        rpc: &Rpc<Q, ImportPlayerRsp>,
        status: FailStatus,
        error: &'static str,
    ) where
        Q: Message + Send + Sync + 'static,
    {
        let dbgate = broker(bus, ServiceKind::Dbgate, 2);
        let route = dbgate.route(rpc);
        let mut service = dbgate.serve(&route, Delivery::Fanout).await.unwrap();
        tokio::spawn(async move {
            while let Some(request) = service.next().await {
                request.fail(status, error).await.unwrap();
            }
        });
    }

    #[tokio::test]
    async fn export_reads_the_player_and_every_block_page() {
        let bus = InProcessBus::new();
        let load = |_: &LoadPlayerReq| LoadPlayerRsp {
            exists: true,
            data_version: 4,
            nickname: "Traveler".to_owned(),
            level: 60,
            blob: vec![1, 2, 3],
            blocks: vec![block(1, 2)],
            next_block_id: 1,
            ..LoadPlayerRsp::default()
        };

        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let _loads = fake(dbgate, |dbgate| dbgate.route(&dbgate::PLAYER_LOAD), load).await;
        let page = |request: &LoadBlocksReq| match request.after_block_id {
            1 => LoadBlocksRsp {
                blocks: vec![block(2, 5)],
                next_block_id: 2,
                ..LoadBlocksRsp::default()
            },
            _ => LoadBlocksRsp {
                blocks: vec![block(3, 1)],
                ..LoadBlocksRsp::default()
            },
        };

        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let _pages = fake(dbgate, |dbgate| dbgate.route(&dbgate::BLOCK_LOAD), page).await;
        let _node = node(&bus, vec![located(PlayerPresence::ONLINE, 2)]).await;
        let _audits = answered_audits(&bus).await;

        let export = router(&bus)
            .export_player(&token(), None, UID)
            .await
            .unwrap();

        assert_eq!((export.uid, export.data_version), (UID.0, 4));
        assert_eq!((export.nickname.as_str(), export.level), ("Traveler", 60));
        assert_eq!(export.player_blob, [1, 2, 3]);
        let blocks: Vec<_> = export
            .blocks
            .iter()
            .map(|block| (block.block_id, block.data_version))
            .collect();
        assert_eq!(blocks, [(1, 2), (2, 5), (3, 1)]);
        assert_eq!(export.blocks[1].blob, 2_u32.to_le_bytes());
        assert!(export.was_online);
    }

    #[tokio::test]
    async fn exporting_an_unknown_player_is_not_found() {
        let bus = InProcessBus::new();
        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_LOAD);
        let _loads = fake(dbgate, pick, |_| LoadPlayerRsp::default()).await;
        let _audits = answered_audits(&bus).await;

        let export = router(&bus).export_player(&token(), None, UID).await;

        assert_eq!(
            export,
            Err(AdminError::NotFound("player 100000001".to_owned()))
        );
    }

    #[tokio::test]
    async fn import_into_another_uid_is_refused() {
        let bus = InProcessBus::new();
        let mut stored = stored(&bus, SaveResult::WRITTEN).await;
        let _audits = answered_audits(&bus).await;

        let other = exported(Uid(100_000_002), [1]);
        let imported = router(&bus)
            .import_player(&token(), None, UID, other, 4)
            .await;

        assert!(
            matches!(imported, Err(AdminError::BadArgument(_))),
            "{imported:?}"
        );
        assert!(stored.holds.try_recv().is_err());
    }

    #[tokio::test]
    async fn import_of_an_online_player_is_refused() {
        let bus = InProcessBus::new();
        let held = Retcode::ANOTHER_LOGIN;
        let mut stored = stored_held(&bus, SaveResult::WRITTEN, held).await;
        let _audits = answered_audits(&bus).await;

        let imported = router(&bus)
            .import_player(&token(), None, UID, exported(UID, [1]), 4)
            .await;

        let online = "Player 100000001 must be offline to import a save.".to_owned();
        assert_eq!(imported, Err(AdminError::BadArgument(online)));
        assert_eq!(stored.holds.recv().await.unwrap().hold_ms, 30_000);
        assert!(stored.begins.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_player_located_online_despite_the_hold_is_refused() {
        for presence in [PlayerPresence::ONLINE, PlayerPresence::SAVE_WAIT] {
            let bus = InProcessBus::new();
            let mut stored = stored(&bus, SaveResult::WRITTEN).await;
            let _node = node(&bus, vec![located(presence, 2)]).await;
            let _audits = answered_audits(&bus).await;

            let imported = router(&bus)
                .import_player(&token(), None, UID, exported(UID, [1]), 4)
                .await;

            let online = must_be_offline(UID);
            assert_eq!(imported, Err(online), "{presence:?}");
            assert_eq!(stored.holds.recv().await.unwrap().hold_ms, 30_000);
            assert!(stored.begins.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn a_hold_refused_for_anything_but_another_login_is_node_unavailable() {
        let bus = InProcessBus::new();
        let mut stored = stored_held(&bus, SaveResult::WRITTEN, Retcode::FAIL).await;
        let _audits = answered_audits(&bus).await;

        let imported = router(&bus)
            .import_player(&token(), None, UID, exported(UID, [1]), 4)
            .await;

        assert_eq!(imported, Err(AdminError::Unavailable("node".to_owned())));
        assert!(stored.begins.try_recv().is_err());
    }

    #[tokio::test]
    async fn import_after_the_save_changed_is_stale() {
        let bus = InProcessBus::new();
        let mut stored = stored(&bus, SaveResult::STALE).await;
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = answered_audits(&bus).await;

        let imported = router(&bus)
            .import_player(&token(), None, UID, exported(UID, [1]), 4)
            .await;

        let stale = "The save changed since the export. Pass its current version.".to_owned();
        assert_eq!(imported, Err(AdminError::BadArgument(stale)));
        let begin = stored.begins.recv().await.unwrap();
        assert_eq!((begin.uid, begin.expected_data_version), (UID.0, 4));
        assert_eq!((begin.nickname.as_str(), begin.level), ("Traveler", 60));
        assert_eq!(begin.blob, [1, 2, 3]);
        assert!(stored.pages.try_recv().unwrap().check_only);
        assert!(stored.pages.try_recv().is_err());
        assert!(stored.commits.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_import_past_the_broker_cap_goes_in_pages_then_commits_every_id() {
        // The largest sealed block.
        const BLOCK_BYTES: usize = 256 * 1024;
        let bus = InProcessBus::new();
        let mut stored = stored(&bus, SaveResult::WRITTEN).await;
        let _node = node(&bus, vec![located(PlayerPresence::OFFLINE, 0)]).await;
        let _audits = answered_audits(&bus).await;
        let mut export = exported(UID, 1..=48);
        for block in &mut export.blocks {
            block.blob = vec![0xff; BLOCK_BYTES];
        }

        let total: usize = export.blocks.iter().map(|block| block.blob.len()).sum();
        assert!(total > DEFAULT_MAX_PAYLOAD);

        let imported = router(&bus)
            .import_player(&token(), None, UID, export, 4)
            .await;

        assert_eq!(imported, Ok(5));
        let (mut checked, mut written) = (Vec::new(), Vec::new());
        while let Ok(page) = stored.pages.try_recv() {
            assert!(page.blocks.len() <= 16);
            assert_eq!((page.uid, page.expected_data_version), (UID.0, 4));
            assert!(
                written.is_empty() || !page.check_only,
                "every page is checked before the first is written"
            );
            let ids = page.blocks.iter().map(|block| block.block_id);
            if page.check_only {
                checked.extend(ids);
            } else {
                written.extend(ids);
            }
        }

        let every: Vec<u32> = (1..=48).collect();
        assert_eq!((&checked, &written), (&every, &every));
        assert_eq!(stored.begins.recv().await.unwrap().block_ids, every);
        let commit = stored.commits.recv().await.unwrap();
        assert_eq!(commit.block_ids, every);
        assert_eq!(
            (commit.expected_data_version, commit.blob),
            (4, vec![1, 2, 3])
        );
    }

    #[tokio::test]
    async fn an_export_with_a_zero_or_repeated_block_id_is_refused_before_any_step() {
        for (ids, error) in [
            (vec![1, 0], "The export holds a block with id 0."),
            (vec![1, 2, 1], "The export holds block 1 twice."),
        ] {
            let bus = InProcessBus::new();
            let mut stored = stored(&bus, SaveResult::WRITTEN).await;
            let _audits = answered_audits(&bus).await;

            let imported = router(&bus)
                .import_player(&token(), None, UID, exported(UID, ids), 4)
                .await;

            assert_eq!(imported, Err(AdminError::BadArgument(error.to_owned())));
            assert!(stored.holds.try_recv().is_err());
            assert!(stored.pages.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn a_bad_blob_in_the_last_page_is_refused_before_any_block_is_written() {
        let bus = InProcessBus::new();
        let corrupt = |page: &ImportBlocksReq| {
            if page.blocks.iter().any(|block| block.block_id == 40) {
                SaveResult::REJECTED
            } else {
                SaveResult::WRITTEN
            }
        };

        let mut stored = stored_paged(&bus, SaveResult::WRITTEN, Retcode::SUCC, corrupt).await;
        let _node = node(&bus, vec![located(PlayerPresence::OFFLINE, 0)]).await;
        let _audits = answered_audits(&bus).await;

        let imported = router(&bus)
            .import_player(&token(), None, UID, exported(UID, 1..=48), 4)
            .await;

        let rejected = AdminError::BadArgument(
            "The save failed verification, so nothing was written.".to_owned(),
        );
        assert_eq!(imported, Err(rejected));
        let mut pages = 0;
        while let Ok(page) = stored.pages.try_recv() {
            assert!(
                page.check_only,
                "page {:?} was written",
                page.blocks[0].block_id
            );
            pages += 1;
        }

        assert_eq!(pages, 3);
        assert!(stored.begins.try_recv().is_err());
        assert!(stored.commits.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_import_dbgate_cannot_hold_is_refused_as_online() {
        let bus = InProcessBus::new();
        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_IMPORT_BEGIN);
        let refused = |_: &ImportPlayerReq| ImportPlayerRsp {
            retcode: Retcode::ANOTHER_LOGIN.0,
            ..ImportPlayerRsp::default()
        };

        let _begins = fake(dbgate, pick, refused).await;
        let holder = broker(&bus, ServiceKind::Node, 1);
        let pick = |node: &Broker| node.route(&node::PLAYER_HOLD);
        let _holds = fake(holder, pick, |_| HoldLoginsRsp::default()).await;
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = answered_audits(&bus).await;

        let imported = router(&bus)
            .import_player(&token(), None, UID, exported(UID, []), 4)
            .await;

        assert_eq!(imported, Err(must_be_offline(UID)));
    }

    #[tokio::test]
    async fn a_block_moved_mid_import_is_internal_and_never_commits() {
        let bus = InProcessBus::new();
        let moved = "block 3 moved during import, rerun";
        let begin = |_: &ImportPlayerReq| ImportPlayerRsp {
            result: SaveResult::WRITTEN,
            ..ImportPlayerRsp::default()
        };

        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_IMPORT_BEGIN);
        let _begins = fake(broker(&bus, ServiceKind::Dbgate, 1), pick, begin).await;
        failing(
            &bus,
            &dbgate::PLAYER_IMPORT_BLOCKS,
            FailStatus::Internal,
            moved,
        )
        .await;
        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_IMPORT_COMMIT);
        let commit = |_: &ImportPlayerReq| ImportPlayerRsp::default();
        let mut commits = fake(broker(&bus, ServiceKind::Dbgate, 3), pick, commit).await;
        let holder = broker(&bus, ServiceKind::Node, 1);
        let pick = |node: &Broker| node.route(&node::PLAYER_HOLD);
        let _holds = fake(holder, pick, |_| HoldLoginsRsp::default()).await;
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = answered_audits(&bus).await;

        let imported = router(&bus)
            .import_player(&token(), None, UID, exported(UID, [1, 2, 3]), 4)
            .await;

        assert_eq!(imported, Err(AdminError::Internal(moved.to_owned())));
        assert!(commits.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_import_step_dbgate_cannot_serve_is_unavailable() {
        let bus = InProcessBus::new();
        let begin = &dbgate::PLAYER_IMPORT_BEGIN;
        failing(&bus, begin, FailStatus::Unavailable, "node unreachable").await;
        let holder = broker(&bus, ServiceKind::Node, 1);
        let pick = |node: &Broker| node.route(&node::PLAYER_HOLD);
        let _holds = fake(holder, pick, |_| HoldLoginsRsp::default()).await;
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = answered_audits(&bus).await;

        let imported = router(&bus)
            .import_player(&token(), None, UID, exported(UID, []), 4)
            .await;

        let unavailable = AdminError::Unavailable("node or dbgate".to_owned());
        assert_eq!(imported, Err(unavailable));
    }

    #[tokio::test(start_paused = true)]
    async fn an_import_step_may_run_past_the_default_request_timeout() {
        let bus = InProcessBus::new();
        let dbgate = broker(&bus, ServiceKind::Dbgate, 1);
        let route = dbgate.route(&dbgate::PLAYER_IMPORT_BEGIN);
        let mut slow = dbgate.serve(&route, Delivery::Fanout).await.unwrap();
        let written = |_: &ImportPlayerReq| ImportPlayerRsp {
            result: SaveResult::WRITTEN,
            stored_data_version: 5,
            ..ImportPlayerRsp::default()
        };

        let pick = |dbgate: &Broker| dbgate.route(&dbgate::PLAYER_IMPORT_COMMIT);
        let _commits = fake(broker(&bus, ServiceKind::Dbgate, 2), pick, written).await;
        let holder = broker(&bus, ServiceKind::Node, 1);
        let pick = |node: &Broker| node.route(&node::PLAYER_HOLD);
        let _holds = fake(holder, pick, |_| HoldLoginsRsp::default()).await;
        let _node = node(&bus, vec![LocatePlayersRsp::default()]).await;
        let _audits = answered_audits(&bus).await;

        let (router, caller) = (router(&bus), token());
        let import = router.import_player(&caller, None, UID, exported(UID, []), 4);
        let late = async {
            let request = slow.next().await.unwrap();
            tokio::time::sleep(Duration::from_secs(10)).await;
            let reply = written(&request.message);
            request.reply(&reply).await.unwrap();
        };

        let (imported, ()) = tokio::join!(import, late);

        assert_eq!(imported, Ok(5));
    }

    #[test]
    fn the_online_count_styles_its_count_and_reads_as_before() {
        assert_eq!(players_online(1).to_plain(), "1 player is online.");
        assert_eq!(
            players_online(1_200).to_plain(),
            "1,200 players are online."
        );
        assert_eq!(
            players_online(1_200),
            Text::new().value("1,200").plain(" players are online.")
        );
    }
}
