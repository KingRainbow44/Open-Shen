use std::net::IpAddr;

use open_shen_admin_api::v1;
use open_shen_commands::{Status, Style, Text};
use open_shen_common::proto::{CalendarEntryBin, EntryConditionBin, ItemCount};
use open_shen_i18n::{FluentValue, Locale};
use open_shen_transport::admin::{
    AdminError, AdminOp, AnnounceOp, CommandSuggestion, ExportedBlock, ExportedPlayer, GodmodeOp,
    GrantItemsOp, GrantProductOp, HealOp, KickOp, OnlineCountOp, ProductKind, ProtoOp, QuestAction,
    QuestOp, QuestReportOp, SendMailOp, SetPropOp, SpawnKind, SpawnOp, StyledLine,
    SuggestCommandRsp, TeleportOp, UnlockMapCategory, UnlockMapOp, admin_op, text_mail,
};
use open_shen_transport::plugin::{MAX_CHANNEL_BYTES, MAX_PAYLOAD_BYTES};
use open_shen_transport::proto::{
    AccountInfo, ApiKeyInfo, AuditEntry, AuditKind, AuditResult, AvatarRenameAuditResult,
    BanAccountReq, BanUidReq, CalendarKeyBin, ChargeBack, CreateAccountReq, DeadOfflineOp,
    FieldRemapEntry, FindPlayerReq, GetAccountReq, ListAuditReq, ListDeadOfflineOpsReq,
    PlayerLocation, PlayerPresence, PlayerRowSummary, PluginMessage, ProtoClearRemapsReq,
    ProtoLoadSchemaReq, ProtoRemapReq, RemoveCalendarEntriesReq, ReplacePermissionsReq,
    ResetAvatarRename, ResetAvatarRenameReason, SendGlobalMailReq, ServerInfo,
    SetCalendarEntriesReq, SetPermissionsReq, UidStandingRsp, find_player_req, get_account_req,
};
use open_shen_transport::{Region, ServerState, ServiceKind, StopServerWindow};

/// `PlayerExport.format` this server writes and reads.
const EXPORT_FORMAT: u32 = 1;

/// `""` is the admin server's own region.
pub fn region(name: &str, locale: Locale) -> Result<Option<Region>, AdminError> {
    if name.is_empty() {
        return Ok(None);
    }
    let region = Region::new(name);

    region.map(Some).map_err(|_| {
        let args = [
            ("region", quoted(name).into()),
            ("max", Region::MAX_LEN.into()),
        ];
        refused(locale, "admin-server-bad-region", &args)
    })
}

fn refused(locale: Locale, id: &str, args: &[(&str, FluentValue)]) -> AdminError {
    AdminError::BadArgument(locale.format(id, args))
}

/// Quotes caller text, escaping `"`, `\`, controls, bidi and zero-width characters.
fn quoted(text: &str) -> String {
    format!("{text:?}")
}

/// The internal op of a `RunOp`.
///
/// A request without an op is a bad argument.
pub fn run_op(request: &v1::RunOpRequest, locale: Locale) -> Result<AdminOp, AdminError> {
    use v1::run_op_request::Op as Api;

    let Some(op) = &request.op else {
        return Err(refused(locale, "admin-server-no-op", &[]));
    };
    let op = match op {
        Api::Give(give) => admin_op::Op::GrantItems(GrantItemsOp {
            items: give.items.iter().map(item).collect(),
            ..GrantItemsOp::default()
        }),
        Api::Teleport(tp) => admin_op::Op::Teleport(TeleportOp {
            scene_id: tp.scene_id,
            x: tp.x,
            y: tp.y,
            z: tp.z,
            ..TeleportOp::default()
        }),
        Api::Spawn(spawn) => admin_op::Op::Spawn(spawn_op(spawn, locale)?),
        Api::SetProp(prop) => admin_op::Op::SetProp(SetPropOp {
            prop: prop.prop.clone(),
            value: prop.value,
            ..SetPropOp::default()
        }),
        Api::Quest(quest) => admin_op::Op::Quest(quest_op(quest, locale)?),
        Api::Heal(_) => admin_op::Op::Heal(HealOp::default()),
        Api::Kick(_) => admin_op::Op::Kick(KickOp::default()),
        Api::OnlineCount(_) => admin_op::Op::OnlineCount(OnlineCountOp::default()),
        Api::Announce(announce) => admin_op::Op::Announce(AnnounceOp {
            text: announce.text.clone(),
            seconds: announce.seconds,
            ..AnnounceOp::default()
        }),
        Api::SendMail(mail) => admin_op::Op::SendMail(SendMailOp {
            title: mail.title.clone(),
            content: mail.content.clone(),
            sender: mail.sender.clone(),
            items: mail.items.iter().map(item).collect(),
            expire_days: mail.expire_days,
            item_limit_type: mail.item_limit_type,
            ..SendMailOp::default()
        }),
        Api::Godmode(godmode) => {
            admin_op::Op::Godmode(GodmodeOp { on: godmode.on, ..GodmodeOp::default() })
        }
        Api::UnlockMap(unlock) => admin_op::Op::UnlockMap(unlock_map_op(unlock, locale)?),
        Api::GrantProduct(product) => admin_op::Op::GrantProduct(product_op(product, locale)?),
        Api::QuestReport(report) => admin_op::Op::QuestReport(QuestReportOp {
            json: report.json,
            main_id: report.main_id,
            ..QuestReportOp::default()
        }),
        Api::AuditResult(verdict) => admin_op::Op::AuditResult(audit_result(verdict, locale)?),
        Api::ChargeBack(charge) => admin_op::Op::ChargeBack(ChargeBack {
            currency: charge.currency,
            amount: charge.amount,
            ..ChargeBack::default()
        }),
        Api::AvatarRenameAuditResult(verdict) => {
            admin_op::Op::AvatarRenameAuditResult(AvatarRenameAuditResult {
                rename_id: verdict.rename_id,
                name: verdict.name.clone(),
                pass: verdict.pass,
                ..AvatarRenameAuditResult::default()
            })
        }
        Api::ResetAvatarRename(reset) => {
            admin_op::Op::ResetAvatarRename(rename_reset(reset, locale)?)
        }
    };

    Ok(AdminOp { op: Some(op), ..AdminOp::default() })
}

fn spawn_op(spawn: &v1::Spawn, locale: Locale) -> Result<SpawnOp, AdminError> {
    let kind = match spawn.kind() {
        v1::spawn::Kind::Monster => SpawnKind::MONSTER,
        v1::spawn::Kind::Gadget => SpawnKind::GADGET,
        v1::spawn::Kind::Unspecified => {
            return Err(refused(locale, "admin-server-spawn-kind", &[]));
        }
    };

    Ok(SpawnOp {
        kind,
        id: spawn.id,
        count: spawn.count,
        level: spawn.level,
        ..SpawnOp::default()
    })
}

fn product_op(product: &v1::GrantProduct, locale: Locale) -> Result<GrantProductOp, AdminError> {
    let kind = match product.kind() {
        v1::grant_product::Kind::Mcoin => ProductKind::MCOIN,
        v1::grant_product::Kind::Card => ProductKind::CARD,
        v1::grant_product::Kind::BattlePass => ProductKind::BATTLE_PASS,
        v1::grant_product::Kind::Unspecified => {
            return Err(refused(locale, "admin-server-product-kind", &[]));
        }
    };

    Ok(GrantProductOp {
        kind,
        config_id: product.config_id,
        ..GrantProductOp::default()
    })
}

/// An unknown category is refused, as prost's getter would read it as all.
fn unlock_map_op(unlock: &v1::UnlockMap, locale: Locale) -> Result<UnlockMapOp, AdminError> {
    let category = match v1::unlock_map::Category::try_from(unlock.category) {
        Ok(v1::unlock_map::Category::All) => UnlockMapCategory::ALL,
        Ok(v1::unlock_map::Category::Waypoints) => UnlockMapCategory::WAYPOINTS,
        Ok(v1::unlock_map::Category::Statues) => UnlockMapCategory::STATUES,
        Ok(v1::unlock_map::Category::Domains) => UnlockMapCategory::DOMAINS,
        Ok(v1::unlock_map::Category::World) => UnlockMapCategory::WORLD,
        Err(_) => {
            return Err(refused(locale, "admin-server-map-category", &[]));
        }
    };

    Ok(UnlockMapOp { category, ..UnlockMapOp::default() })
}

/// A forced finish is refused as the console refuses `quest finish --force`.
fn quest_op(quest: &v1::Quest, locale: Locale) -> Result<QuestOp, AdminError> {
    let action = match quest.action() {
        v1::quest::Action::Accept => QuestAction::ACCEPT,
        v1::quest::Action::Finish if quest.force => {
            return Err(refused(locale, "admin-server-force-finish", &[]));
        }
        v1::quest::Action::Finish => QuestAction::FINISH,
        v1::quest::Action::Unspecified => {
            return Err(refused(locale, "admin-server-quest-action", &[]));
        }
    };
    Ok(QuestOp {
        action,
        quest_id: quest.quest_id,
        force: quest.force,
        ..QuestOp::default()
    })
}

fn audit_result(verdict: &v1::AuditResult, locale: Locale) -> Result<AuditResult, AdminError> {
    let kind = match verdict.kind() {
        v1::audit_result::Kind::Nickname => AuditKind::NICKNAME,
        v1::audit_result::Kind::Signature => AuditKind::SIGNATURE,
        v1::audit_result::Kind::Unspecified => {
            return Err(refused(locale, "admin-server-audit-kind", &[]));
        }
    };

    Ok(AuditResult {
        kind,
        content: verdict.content.clone(),
        pass: verdict.pass,
        ..AuditResult::default()
    })
}

fn rename_reset(
    reset: &v1::ResetAvatarRename,
    locale: Locale,
) -> Result<ResetAvatarRename, AdminError> {
    let reason = match reset.reason() {
        v1::reset_avatar_rename::Reason::IpBlackList => ResetAvatarRenameReason::IP_BLACK_LIST,
        v1::reset_avatar_rename::Reason::QuestAudit => ResetAvatarRenameReason::QUEST_AUDIT,
        v1::reset_avatar_rename::Reason::Active => ResetAvatarRenameReason::ACTIVE,
        v1::reset_avatar_rename::Reason::Unspecified => {
            return Err(refused(locale, "admin-server-rename-reason", &[]));
        }
    };

    Ok(ResetAvatarRename {
        avatar_id: reset.avatar_id,
        reason,
        ..ResetAvatarRename::default()
    })
}

fn item(stack: &v1::ItemStack) -> ItemCount {
    ItemCount {
        item: stack.item_id,
        count: stack.count,
        ..ItemCount::default()
    }
}

pub fn account(info: AccountInfo) -> v1::Account {
    v1::Account {
        account_id: info.account_id,
        username: info.username,
        permissions: info.permissions,
        created_at_ms: info.created_at_ms,
        banned_until_ms: info.banned_until_ms,
        ban_reason: info.ban_reason,
        deleted_at_ms: info.deleted_at_ms,
    }
}

pub fn api_key(info: ApiKeyInfo) -> v1::ApiKey {
    v1::ApiKey {
        name: info.name,
        created_at_ms: info.created_at_ms,
        created_by: info.created_by,
    }
}

pub fn create_account(request: v1::CreateAccountRequest) -> CreateAccountReq {
    CreateAccountReq {
        username: request.username,
        email: request.email,
        password: request.password,
        permissions: request.permissions,
        ..CreateAccountReq::default()
    }
}

pub fn set_permissions(request: v1::SetPermissionsRequest) -> SetPermissionsReq {
    SetPermissionsReq {
        account_id: request.account_id,
        permissions: request.permissions,
        ..SetPermissionsReq::default()
    }
}

pub fn get_account(request: v1::GetAccountRequest) -> GetAccountReq {
    let key = request.by.map(|by| match by {
        v1::get_account_request::By::AccountId(id) => get_account_req::Key::AccountId(id),
        v1::get_account_request::By::Username(name) => get_account_req::Key::Username(name),
    });

    GetAccountReq { key, ..GetAccountReq::default() }
}

pub fn find_players(request: &v1::FindPlayersRequest) -> FindPlayerReq {
    use v1::find_players_request::By;

    let by = request.by.as_ref().map(|by| match by {
        By::Uid(uid) => find_player_req::By::Uid(*uid),
        By::AccountId(id) => find_player_req::By::AccountId(*id),
        By::Nickname(name) => find_player_req::By::Nickname(name.clone()),
    });

    FindPlayerReq {
        by,
        limit: request.limit,
        ..FindPlayerReq::default()
    }
}

pub fn player_row(row: PlayerRowSummary) -> v1::PlayerRow {
    v1::PlayerRow {
        uid: row.uid,
        nickname: row.nickname,
        level: row.level,
        data_version: row.data_version,
        updated_at_ms: row.updated_at_ms,
        sealed_bytes: row.sealed_bytes,
    }
}

/// A login node granted but the game has not committed yet is neither state.
pub fn presence(location: PlayerLocation) -> v1::PlayerPresence {
    let state = match location.presence {
        PlayerPresence::ONLINE => v1::PresenceState::Online,
        PlayerPresence::SAVE_WAIT => v1::PresenceState::SaveWait,
        PlayerPresence::OFFLINE => v1::PresenceState::Offline,
        _ => v1::PresenceState::Unspecified,
    };

    v1::PlayerPresence {
        uid: location.uid,
        state: state as i32,
        game_id: location.game_id,
        gate_id: location.gate_id,
    }
}

/// `""` is every kind, else a server kind's label such as `"game"`.
pub fn server_kind(label: &str, locale: Locale) -> Result<u32, AdminError> {
    if label.is_empty() {
        return Ok(0);
    }
    let kind = ServiceKind::from_label(label);

    kind.map(|kind| u32::from(kind as u8)).ok_or_else(|| {
        let labels: Vec<&str> = ServiceKind::ALL.iter().map(|kind| kind.label()).collect();
        let args = [
            ("kind", quoted(label).into()),
            ("kinds", labels.join(", ").into()),
        ];
        refused(locale, "admin-server-bad-server-kind", &args)
    })
}

/// The operator's message for `asked`'s plugin, refused past the size plugins take.
pub fn plugin_message(
    asked: &v1::SendPluginMessageRequest,
    locale: Locale,
) -> Result<PluginMessage, AdminError> {
    if asked.channel.len() > MAX_CHANNEL_BYTES || asked.payload.len() > MAX_PAYLOAD_BYTES {
        let args = [
            ("channel", MAX_CHANNEL_BYTES.into()),
            ("payload", MAX_PAYLOAD_BYTES.into()),
        ];
        return Err(refused(locale, "admin-server-plugin-message-size", &args));
    }

    Ok(PluginMessage {
        to_plugin: asked.plugin.clone(),
        channel: asked.channel.clone(),
        payload: asked.payload.clone(),
        ..PluginMessage::default()
    })
}

pub fn server(info: ServerInfo) -> v1::Server {
    let kind = u8::try_from(info.kind).ok().and_then(ServiceKind::from_u8);
    let state = match ServerState::from_status(info.status) {
        ServerState::Live => "live",
        ServerState::Draining => "draining",
    };

    v1::Server {
        kind: kind.map_or_else(|| info.kind.to_string(), |kind| kind.label().to_owned()),
        id: info.server_id,
        load: info.load,
        max_load: info.max_load,
        state: state.to_owned(),
    }
}

/// The file form of an export, stamped with the time it was taken.
pub fn player_export(player: ExportedPlayer, exported_at_ms: u64) -> v1::PlayerExport {
    let blocks = player.blocks.into_iter().map(|block| v1::ExportBlock {
        block_id: block.block_id,
        data_version: block.data_version,
        blob: block.blob,
    });

    v1::PlayerExport {
        format: EXPORT_FORMAT,
        uid: player.uid,
        data_version: player.data_version,
        nickname: player.nickname,
        level: player.level,
        player_blob: player.player_blob,
        blocks: blocks.collect(),
        exported_at_ms,
    }
}

/// Converts an export file back to a player.
///
/// An export of another format than 1 is refused.
/// `was_online` is not part of the file.
pub fn exported_player(
    export: v1::PlayerExport,
    locale: Locale,
) -> Result<ExportedPlayer, AdminError> {
    if export.format != EXPORT_FORMAT {
        let args = [
            ("format", export.format.into()),
            ("wanted", EXPORT_FORMAT.into()),
        ];
        return Err(refused(locale, "admin-server-export-format", &args));
    }
    let blocks = export.blocks.into_iter().map(|block| ExportedBlock {
        block_id: block.block_id,
        data_version: block.data_version,
        blob: block.blob,
        ..ExportedBlock::default()
    });

    Ok(ExportedPlayer {
        uid: export.uid,
        data_version: export.data_version,
        nickname: export.nickname,
        level: export.level,
        player_blob: export.player_blob,
        blocks: blocks.collect(),
        ..ExportedPlayer::default()
    })
}

pub fn ban_account(request: v1::BanAccountRequest) -> BanAccountReq {
    BanAccountReq {
        account_id: request.account_id,
        until_ms: request.until_ms,
        reason: request.reason,
        ..BanAccountReq::default()
    }
}

pub fn ban_player(request: &v1::BanPlayerRequest) -> BanUidReq {
    BanUidReq {
        uid: request.uid,
        until_ms: request.until_ms,
        reason: request.reason.clone(),
        ..BanUidReq::default()
    }
}

pub fn player_standing(uid: u32, standing: UidStandingRsp) -> v1::PlayerStandingReply {
    v1::PlayerStandingReply {
        uid,
        banned_until_ms: standing.banned_until_ms,
        deleted_at_ms: standing.deleted_at_ms,
        purge_after_ms: standing.purge_after_ms,
    }
}

pub fn replace_permissions(request: v1::ReplacePermissionsRequest) -> ReplacePermissionsReq {
    ReplacePermissionsReq {
        from: request.from,
        to: request.to,
        ..ReplacePermissionsReq::default()
    }
}

/// Turns the CLI's mail shape into a text mail.
///
/// `created_before_ms` 0 stays 0 for the router.
pub fn global_mail(request: &v1::SendGlobalMailRequest) -> SendGlobalMailReq {
    let mail = request.mail.as_ref().map(|mail| {
        text_mail(&SendMailOp {
            title: mail.title.clone(),
            content: mail.content.clone(),
            sender: mail.sender.clone(),
            items: mail.items.iter().map(item).collect(),
            expire_days: mail.expire_days,
            item_limit_type: mail.item_limit_type,
            ..SendMailOp::default()
        })
    });

    SendGlobalMailReq {
        mail,
        begin_at_ms: request.begin_at_ms,
        end_at_ms: request.end_at_ms,
        created_before_ms: request.created_before_ms,
        ..SendGlobalMailReq::default()
    }
}

/// Kinds pass as their codes, and the router refuses one multi does not know.
pub fn calendar_entries(request: &v1::SetCalendarEntriesRequest) -> SetCalendarEntriesReq {
    SetCalendarEntriesReq {
        entries: request.entries.iter().map(calendar_entry).collect(),
        ..SetCalendarEntriesReq::default()
    }
}

fn calendar_entry(entry: &v1::CalendarEntry) -> CalendarEntryBin {
    let conditions = entry.conditions.iter().map(|condition| EntryConditionBin {
        kind: condition.kind,
        params: condition.params.clone(),
        ..EntryConditionBin::default()
    });

    CalendarEntryBin {
        kind: calendar_kind(entry.kind),
        id: entry.id,
        ref_id: entry.ref_id,
        begin_ms: entry.begin_at_ms,
        end_ms: entry.end_at_ms,
        conditions: conditions.collect(),
        payload: entry.payload.clone(),
        ..CalendarEntryBin::default()
    }
}

pub fn calendar_keys(request: &v1::RemoveCalendarEntriesRequest) -> RemoveCalendarEntriesReq {
    let keys = request.keys.iter().map(|key| CalendarKeyBin {
        kind: calendar_kind(key.kind),
        id: key.id,
        ..CalendarKeyBin::default()
    });

    RemoveCalendarEntriesReq {
        keys: keys.collect(),
        ..RemoveCalendarEntriesReq::default()
    }
}

/// The API enum's values are the calendar codes.
///
/// A negative one becomes 0 and is refused.
fn calendar_kind(kind: i32) -> u32 {
    u32::try_from(kind).unwrap_or_default()
}

pub fn list_dead_ops(request: &v1::ListDeadOpsRequest) -> ListDeadOfflineOpsReq {
    ListDeadOfflineOpsReq {
        uid: request.uid,
        after_uid: request.after_uid,
        after_seq: request.after_seq,
        limit: request.limit,
        ..ListDeadOfflineOpsReq::default()
    }
}

pub fn dead_op(op: DeadOfflineOp) -> v1::DeadOp {
    v1::DeadOp {
        uid: op.uid,
        seq: op.seq,
        kind: op.kind,
        reason: op.reason,
        created_at_ms: op.created_at,
        parked_at_ms: op.parked_at,
        payload_bytes: u32::try_from(op.payload.len()).unwrap_or(u32::MAX),
    }
}

pub fn remap(request: &v1::RemapProtoRequest) -> ProtoOp {
    let entries = request.entries.iter().map(|entry| FieldRemapEntry {
        message: entry.message.clone(),
        field: entry.field.clone(),
        number: entry.number,
        ..FieldRemapEntry::default()
    });

    ProtoOp::Remap(ProtoRemapReq {
        version: request.version.clone(),
        entries: entries.collect(),
        ..ProtoRemapReq::default()
    })
}

pub fn clear_remaps(request: &v1::ProtoVersionRequest) -> ProtoOp {
    ProtoOp::ClearRemaps(ProtoClearRemapsReq {
        version: request.version.clone(),
        ..ProtoClearRemapsReq::default()
    })
}

pub fn load_schema(request: &v1::LoadProtoSchemaRequest) -> ProtoOp {
    ProtoOp::LoadSchema(ProtoLoadSchemaReq {
        version: request.version.clone(),
        dir: request.dir.clone(),
        ..ProtoLoadSchemaReq::default()
    })
}

/// An `allow_ips` entry that is not an IP address is a bad argument.
pub fn maintenance_window(
    request: &v1::SetMaintenanceRequest,
    locale: Locale,
) -> Result<StopServerWindow, AdminError> {
    let mut allow_ips = Vec::with_capacity(request.allow_ips.len());
    for text in &request.allow_ips {
        let ip = text.parse::<IpAddr>().map_err(|_| {
            refused(
                locale,
                "admin-server-bad-ip",
                &[("ip", quoted(text).into())],
            )
        })?;
        allow_ips.push(ip);
    }

    Ok(StopServerWindow {
        begin_unix_secs: request.begin,
        end_unix_secs: request.end,
        url: request.url.clone(),
        message: request.message.clone(),
        allow_ips,
    })
}

pub fn list_audit(request: v1::ListAuditRequest) -> ListAuditReq {
    ListAuditReq {
        since_ms: request.since_ms,
        until_ms: request.until_ms,
        caller: request.caller,
        target_uid: request.target_uid,
        limit: request.limit,
        ..ListAuditReq::default()
    }
}

pub fn audit_row(entry: AuditEntry) -> v1::AuditRow {
    v1::AuditRow {
        id: entry.id,
        at_ms: entry.at_ms,
        caller: entry.caller,
        op: entry.op,
        region: entry.region,
        target_uid: entry.target_uid,
        outcome: entry.outcome,
        line: entry.line,
        canonical_line: entry.canonical_line,
    }
}

/// A style this build lacks reads as plain, as `Text` reads it.
pub fn styled_line(line: &StyledLine) -> v1::StyledLine {
    let span = |span: &open_shen_commands::Span| v1::StyledSpan {
        text: span.text.clone(),
        style: text_style(span.style).into(),
    };

    v1::StyledLine {
        spans: Text::from(line).spans().iter().map(span).collect(),
    }
}

pub fn command_status(status: Status) -> v1::CommandStatus {
    match status {
        Status::Success => v1::CommandStatus::Success,
        Status::Info => v1::CommandStatus::Info,
        Status::Warning => v1::CommandStatus::Warning,
        Status::Error => v1::CommandStatus::Error,
    }
}

fn text_style(style: Style) -> v1::TextStyle {
    match style {
        Style::Plain => v1::TextStyle::Plain,
        Style::Muted => v1::TextStyle::Muted,
        Style::Heading => v1::TextStyle::Heading,
        Style::Command => v1::TextStyle::Command,
        Style::Argument => v1::TextStyle::Argument,
        Style::Value => v1::TextStyle::Value,
        Style::Player => v1::TextStyle::Player,
        Style::Success => v1::TextStyle::Success,
        Style::Warning => v1::TextStyle::Warning,
        Style::Error => v1::TextStyle::Error,
    }
}

pub fn suggestions(rsp: SuggestCommandRsp) -> v1::SuggestCommandReply {
    let item = |item: CommandSuggestion| v1::Suggestion { insert: item.insert, label: item.label };

    v1::SuggestCommandReply {
        start: rsp.start,
        end: rsp.end,
        items: rsp.items.into_iter().map(item).collect(),
        hints: rsp.hints,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_common::proto::mail_body;
    use open_shen_transport::admin::{ExportedBlock, SpawnKind};
    use open_shen_transport::proto::{
        AuditKind, ProtoClearRemapsReq, ProtoLoadSchemaReq, ServerStatus,
    };

    use super::*;

    fn run_op_of(op: v1::run_op_request::Op) -> v1::RunOpRequest {
        v1::RunOpRequest {
            target_uid: 100_000_001,
            op: Some(op),
            ..v1::RunOpRequest::default()
        }
    }

    fn stack(item_id: u32, count: u32) -> v1::ItemStack {
        v1::ItemStack { item_id, count }
    }

    fn item(item: u32, count: u32) -> ItemCount {
        ItemCount { item, count, ..ItemCount::default() }
    }

    #[test]
    fn every_run_op_variant_converts_to_the_internal_op() {
        use v1::run_op_request::Op as Api;

        let spawn = v1::Spawn {
            kind: v1::spawn::Kind::Gadget as i32,
            id: 70_210_101,
            count: 2,
            level: 10,
        };
        let mail = v1::SendMail {
            title: "Hi".to_owned(),
            content: "Welcome".to_owned(),
            sender: "Ops".to_owned(),
            items: vec![stack(202, 10)],
            expire_days: 7,
            item_limit_type: 7,
        };
        let teleport = v1::Teleport { scene_id: 3, x: 1.0, y: 2.0, z: 3.0 };
        let cases = [
            Api::Give(v1::GiveItems { items: vec![stack(202, 1000)] }),
            Api::Teleport(teleport),
            Api::Spawn(spawn),
            Api::SetProp(v1::SetProp { prop: "player_level".to_owned(), value: 60 }),
            Api::Quest(v1::Quest {
                action: v1::quest::Action::Accept as i32,
                quest_id: 35_501,
                force: true,
            }),
            Api::Heal(v1::Heal {}),
            Api::Kick(v1::Kick {}),
            Api::OnlineCount(v1::OnlineCount {}),
            Api::Announce(v1::Announce { text: "Restart".to_owned(), seconds: 60 }),
            Api::SendMail(mail),
            Api::Godmode(v1::Godmode { on: true }),
            Api::UnlockMap(v1::UnlockMap { category: v1::unlock_map::Category::Statues as i32 }),
            Api::GrantProduct(v1::GrantProduct {
                kind: v1::grant_product::Kind::Card as i32,
                config_id: 101,
            }),
            Api::QuestReport(v1::QuestReport { json: true, main_id: 353 }),
            Api::AuditResult(v1::AuditResult {
                kind: v1::audit_result::Kind::Signature as i32,
                content: "hello".to_owned(),
                pass: false,
            }),
            Api::ChargeBack(v1::ChargeBack { currency: 201, amount: 100 }),
            Api::AvatarRenameAuditResult(v1::AvatarRenameAuditResult {
                rename_id: 1,
                name: "Scara".to_owned(),
                pass: true,
            }),
            Api::ResetAvatarRename(v1::ResetAvatarRename {
                avatar_id: 10_000_075,
                reason: v1::reset_avatar_rename::Reason::Active as i32,
            }),
        ];
        for case in cases {
            let op = run_op(&run_op_of(case.clone()), Locale::EnUs)
                .unwrap()
                .op
                .unwrap();
            match (case, op) {
                (Api::Give(_), admin_op::Op::GrantItems(give)) => {
                    assert_eq!(give.items, [item(202, 1000)]);
                }
                (Api::Teleport(_), admin_op::Op::Teleport(tp)) => {
                    assert_eq!((tp.scene_id, tp.x, tp.y, tp.z), (3, 1.0, 2.0, 3.0));
                }
                (Api::Spawn(_), admin_op::Op::Spawn(spawn)) => {
                    assert_eq!(spawn.kind, SpawnKind::GADGET);
                    assert_eq!((spawn.id, spawn.count, spawn.level), (70_210_101, 2, 10));
                }
                (Api::SetProp(_), admin_op::Op::SetProp(prop)) => {
                    assert_eq!((prop.prop.as_str(), prop.value), ("player_level", 60));
                }
                (Api::Quest(_), admin_op::Op::Quest(quest)) => {
                    assert_eq!(quest.action, QuestAction::ACCEPT);
                    assert_eq!((quest.quest_id, quest.force), (35_501, true));
                }
                (Api::Heal(_), admin_op::Op::Heal(_)) => {}
                (Api::Kick(_), admin_op::Op::Kick(_)) => {}
                (Api::OnlineCount(_), admin_op::Op::OnlineCount(_)) => {}
                (Api::Announce(_), admin_op::Op::Announce(announce)) => {
                    assert_eq!((announce.text.as_str(), announce.seconds), ("Restart", 60));
                }
                (Api::SendMail(_), admin_op::Op::SendMail(mail)) => {
                    assert_eq!(
                        (mail.title.as_str(), mail.content.as_str()),
                        ("Hi", "Welcome")
                    );
                    assert_eq!(mail.sender, "Ops");
                    assert_eq!(mail.items, [item(202, 10)]);
                    assert_eq!((mail.expire_days, mail.item_limit_type), (7, 7));
                }
                (Api::Godmode(_), admin_op::Op::Godmode(godmode)) => assert!(godmode.on),
                (Api::UnlockMap(_), admin_op::Op::UnlockMap(unlock)) => {
                    assert_eq!(unlock.category, UnlockMapCategory::STATUES);
                }
                (Api::GrantProduct(_), admin_op::Op::GrantProduct(product)) => {
                    assert_eq!((product.kind, product.config_id), (ProductKind::CARD, 101));
                }
                (Api::QuestReport(_), admin_op::Op::QuestReport(report)) => {
                    assert_eq!((report.json, report.main_id), (true, 353));
                }
                (Api::AuditResult(_), admin_op::Op::AuditResult(verdict)) => {
                    assert_eq!(verdict.kind, AuditKind::SIGNATURE);
                    assert_eq!((verdict.content.as_str(), verdict.pass), ("hello", false));
                }
                (Api::ChargeBack(_), admin_op::Op::ChargeBack(charge)) => {
                    assert_eq!(
                        (charge.currency, charge.amount, charge.reason),
                        (201, 100, 0)
                    );
                }
                (
                    Api::AvatarRenameAuditResult(_),
                    admin_op::Op::AvatarRenameAuditResult(verdict),
                ) => {
                    assert_eq!(
                        (verdict.rename_id, verdict.name.as_str(), verdict.pass),
                        (1, "Scara", true)
                    );
                }
                (Api::ResetAvatarRename(_), admin_op::Op::ResetAvatarRename(reset)) => {
                    assert_eq!(
                        (reset.avatar_id, reset.reason),
                        (10_000_075, ResetAvatarRenameReason::ACTIVE)
                    );
                }
                (case, op) => panic!("{case:?} became {op:?}"),
            }
        }
    }

    #[test]
    fn an_op_without_a_variant_is_invalid_argument() {
        let empty = v1::RunOpRequest::default();
        assert!(matches!(
            run_op(&empty, Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn an_unspecified_spawn_kind_is_a_bad_argument() {
        let spawn = v1::run_op_request::Op::Spawn(v1::Spawn::default());
        assert!(matches!(
            run_op(&run_op_of(spawn), Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn an_unlock_map_without_a_category_unlocks_everything() {
        let unlock = v1::run_op_request::Op::UnlockMap(v1::UnlockMap::default());
        let Some(admin_op::Op::UnlockMap(op)) =
            run_op(&run_op_of(unlock), Locale::EnUs).unwrap().op
        else {
            panic!("not an unlock map");
        };
        assert_eq!(op.category, UnlockMapCategory::ALL);
    }

    #[test]
    fn an_unknown_unlock_map_category_is_a_bad_argument() {
        let unlock = v1::run_op_request::Op::UnlockMap(v1::UnlockMap { category: 99 });
        assert!(matches!(
            run_op(&run_op_of(unlock), Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn a_battle_pass_product_converts_to_the_battle_pass_kind() {
        let product = v1::run_op_request::Op::GrantProduct(v1::GrantProduct {
            kind: v1::grant_product::Kind::BattlePass as i32,
            config_id: 0,
        });
        let Some(admin_op::Op::GrantProduct(op)) =
            run_op(&run_op_of(product), Locale::EnUs).unwrap().op
        else {
            panic!("not a product grant");
        };
        assert_eq!((op.kind, op.config_id), (ProductKind::BATTLE_PASS, 0));
    }

    #[test]
    fn an_unspecified_product_kind_is_a_bad_argument() {
        let product = v1::run_op_request::Op::GrantProduct(v1::GrantProduct {
            kind: v1::grant_product::Kind::Unspecified as i32,
            config_id: 101,
        });
        assert!(matches!(
            run_op(&run_op_of(product), Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn a_quest_finish_converts_without_force() {
        let finish = v1::run_op_request::Op::Quest(v1::Quest {
            action: v1::quest::Action::Finish as i32,
            quest_id: 35_501,
            force: false,
        });

        let op = run_op(&run_op_of(finish), Locale::EnUs).unwrap().op;

        let Some(admin_op::Op::Quest(quest)) = op else {
            panic!("{op:?} is not a quest op");
        };
        assert_eq!(quest.action, QuestAction::FINISH);
        assert_eq!((quest.quest_id, quest.force), (35_501, false));
    }

    #[test]
    fn a_quest_without_an_action_or_a_forced_finish_is_a_bad_argument() {
        let quest = |action: v1::quest::Action, force| {
            v1::run_op_request::Op::Quest(v1::Quest {
                action: action as i32,
                quest_id: 35_501,
                force,
            })
        };
        let refused = [
            quest(v1::quest::Action::Unspecified, false),
            quest(v1::quest::Action::Finish, true),
        ];
        for op in refused {
            assert!(
                matches!(
                    run_op(&run_op_of(op.clone()), Locale::EnUs),
                    Err(AdminError::BadArgument(_))
                ),
                "{op:?}"
            );
        }
    }

    #[test]
    fn a_region_name_must_be_a_valid_region() {
        assert_eq!(region("", Locale::EnUs).unwrap(), None);
        assert_eq!(
            region("east", Locale::EnUs).unwrap(),
            Some(Region::new("east").unwrap())
        );
        assert!(matches!(
            region("global", Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
        assert_eq!(
            region("e\x1b[2J", Locale::EnUs).unwrap_err().to_string(),
            "\"e\\u{1b}[2J\" is not a region name. A region name is at most 32 lowercase \
             letters, digits and underscores, starts with a letter and is not \"global\"."
        );
    }

    #[test]
    fn echoed_caller_text_escapes_quotes_and_hidden_characters_only() {
        assert_eq!(quoted("Lumine's"), "\"Lumine's\"");
        assert_eq!(quoted("été"), "\"été\"");
        assert_eq!(quoted("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(quoted("ab\u{202e}cd\u{200b}"), r#""ab\u{202e}cd\u{200b}""#);
        assert_eq!(quoted("a\tb\n"), r#""a\tb\n""#);
    }

    #[test]
    fn a_server_kind_is_its_label_and_empty_is_every_kind() {
        assert_eq!(server_kind("", Locale::EnUs).unwrap(), 0);
        assert_eq!(
            server_kind("game", Locale::EnUs).unwrap(),
            ServiceKind::Game as u32
        );
        assert!(matches!(
            server_kind("cache", Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn a_plugin_message_past_either_limit_is_refused_in_the_callers_language() {
        let asked = |channel: usize, payload: usize| v1::SendPluginMessageRequest {
            plugin: "greeter".to_owned(),
            channel: "c".repeat(channel),
            payload: vec![0; payload],
            ..v1::SendPluginMessageRequest::default()
        };
        let refused = |asked| match plugin_message(&asked, Locale::DeDe) {
            Err(AdminError::BadArgument(text)) => text,
            other => panic!("not refused: {other:?}"),
        };

        let fits = plugin_message(&asked(MAX_CHANNEL_BYTES, MAX_PAYLOAD_BYTES), Locale::EnUs);

        assert_eq!(fits.unwrap().to_plugin, "greeter");
        let german = Locale::DeDe.format(
            "admin-server-plugin-message-size",
            &[
                ("channel", MAX_CHANNEL_BYTES.into()),
                ("payload", MAX_PAYLOAD_BYTES.into()),
            ],
        );
        assert_ne!(german, "admin-server-plugin-message-size");
        assert_eq!(refused(asked(MAX_CHANNEL_BYTES + 1, 0)), german);
        assert_eq!(refused(asked(0, MAX_PAYLOAD_BYTES + 1)), german);
    }

    #[test]
    fn a_server_shows_its_kind_label_and_state() {
        let info = ServerInfo {
            kind: ServiceKind::Gate as u32,
            server_id: 2,
            load: 10,
            max_load: 100,
            status: ServerStatus::DRAINING,
            ..ServerInfo::default()
        };

        let server = server(info);

        assert_eq!((server.kind.as_str(), server.id), ("gate", 2));
        assert_eq!((server.load, server.max_load), (10, 100));
        assert_eq!(server.state, "draining");
    }

    #[test]
    fn presence_maps_each_state() {
        let cases = [
            (PlayerPresence::ONLINE, v1::PresenceState::Online),
            (PlayerPresence::SAVE_WAIT, v1::PresenceState::SaveWait),
            (PlayerPresence::OFFLINE, v1::PresenceState::Offline),
            (PlayerPresence::PENDING, v1::PresenceState::Unspecified),
        ];
        for (internal, api) in cases {
            let location = PlayerLocation {
                uid: 1,
                presence: internal,
                game_id: 2,
                gate_id: 3,
                ..PlayerLocation::default()
            };
            let presence = presence(location);
            assert_eq!(presence.state(), api);
            assert_eq!(
                (presence.uid, presence.game_id, presence.gate_id),
                (1, 2, 3)
            );
        }
    }

    #[test]
    fn find_players_keeps_its_key_and_limit() {
        let request = v1::FindPlayersRequest {
            by: Some(v1::find_players_request::By::Nickname("Trav".to_owned())),
            limit: 5,
            ..v1::FindPlayersRequest::default()
        };

        let find = find_players(&request);

        assert_eq!(
            find.by,
            Some(find_player_req::By::Nickname("Trav".to_owned()))
        );
        assert_eq!(find.limit, 5);
    }

    #[test]
    fn an_account_keeps_its_standing() {
        let info = AccountInfo {
            account_id: 7,
            username: "alice".to_owned(),
            permissions: "command.*".to_owned(),
            created_at_ms: 1,
            banned_until_ms: 2,
            ban_reason: "spam".to_owned(),
            deleted_at_ms: 3,
            ..AccountInfo::default()
        };

        let account = account(info);

        assert_eq!(
            (account.account_id, account.username.as_str()),
            (7, "alice")
        );
        assert_eq!(account.permissions, "command.*");
        assert_eq!((account.created_at_ms, account.banned_until_ms), (1, 2));
        assert_eq!(
            (account.ban_reason.as_str(), account.deleted_at_ms),
            ("spam", 3)
        );
    }

    #[test]
    fn get_account_keeps_its_key() {
        let by_id = v1::GetAccountRequest {
            by: Some(v1::get_account_request::By::AccountId(7)),
        };

        assert_eq!(
            get_account(by_id).key,
            Some(get_account_req::Key::AccountId(7))
        );
        assert_eq!(get_account(v1::GetAccountRequest::default()).key, None);
    }

    #[test]
    fn an_unspecified_rename_reset_reason_is_a_bad_argument() {
        let reset = v1::run_op_request::Op::ResetAvatarRename(v1::ResetAvatarRename::default());
        assert!(matches!(
            run_op(&run_op_of(reset), Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn an_unspecified_audit_kind_is_a_bad_argument() {
        let verdict = v1::run_op_request::Op::AuditResult(v1::AuditResult::default());
        assert!(matches!(
            run_op(&run_op_of(verdict), Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    fn exported() -> ExportedPlayer {
        ExportedPlayer {
            uid: 100_000_001,
            data_version: 4,
            nickname: "Traveler".to_owned(),
            level: 60,
            player_blob: vec![1, 2, 3],
            blocks: vec![ExportedBlock {
                block_id: 3,
                data_version: 7,
                blob: vec![4, 5],
                ..ExportedBlock::default()
            }],
            ..ExportedPlayer::default()
        }
    }

    #[test]
    fn an_exported_player_round_trips_through_the_api_export() {
        let export = player_export(exported(), 1_800_000_000_000);

        assert_eq!(
            (export.format, export.exported_at_ms),
            (1, 1_800_000_000_000)
        );
        assert_eq!(exported_player(export, Locale::EnUs), Ok(exported()));
    }

    #[test]
    fn an_export_of_another_format_is_a_bad_argument() {
        let export = v1::PlayerExport { format: 2, ..player_export(exported(), 1) };

        assert!(matches!(
            exported_player(export, Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn bans_carry_their_end_and_reason() {
        let account = ban_account(v1::BanAccountRequest {
            account_id: 7,
            until_ms: 99,
            reason: "spam".to_owned(),
        });
        let player = ban_player(&v1::BanPlayerRequest {
            region: "east".to_owned(),
            uid: 100_000_001,
            until_ms: 0,
            reason: "cheating".to_owned(),
        });

        assert_eq!((account.account_id, account.until_ms), (7, 99));
        assert_eq!(account.reason, "spam");
        assert_eq!((player.uid, player.until_ms), (100_000_001, 0));
        assert_eq!(player.reason, "cheating");
    }

    #[test]
    fn a_player_standing_keeps_its_times() {
        let standing = UidStandingRsp {
            banned_until_ms: 1,
            deleted_at_ms: 2,
            purge_after_ms: 3,
            ..UidStandingRsp::default()
        };

        let reply = player_standing(100_000_001, standing);

        assert_eq!(reply.uid, 100_000_001);
        assert_eq!(
            (
                reply.banned_until_ms,
                reply.deleted_at_ms,
                reply.purge_after_ms
            ),
            (1, 2, 3)
        );
    }

    #[test]
    fn a_global_mail_carries_its_window_and_text_body() {
        let request = v1::SendGlobalMailRequest {
            region: String::new(),
            mail: Some(v1::SendMail {
                title: "Patch".to_owned(),
                content: "Sorry".to_owned(),
                sender: "Ops".to_owned(),
                items: vec![stack(201, 300)],
                expire_days: 30,
                item_limit_type: 7,
            }),
            begin_at_ms: 1,
            end_at_ms: 2,
            created_before_ms: 0,
        };

        let mail = global_mail(&request);

        assert_eq!(
            (mail.begin_at_ms, mail.end_at_ms, mail.created_before_ms),
            (1, 2, 0)
        );
        let body = mail.mail.unwrap();
        let Some(mail_body::Content::Text(text)) = body.content else {
            panic!("the mail is not a text mail");
        };
        assert_eq!(
            (text.title.as_str(), text.sender.as_str()),
            ("Patch", "Ops")
        );
        assert_eq!(body.items[0].item, Some(item(201, 300)));
        assert_eq!((body.expire_days, body.item_limit_type), (30, 7));
    }

    #[test]
    fn calendar_entries_keep_every_field_and_their_kind_code() {
        let request = v1::SetCalendarEntriesRequest {
            region: String::new(),
            entries: vec![v1::CalendarEntry {
                kind: v1::CalendarKind::GachaBanner as i32,
                id: 900,
                ref_id: 50,
                begin_at_ms: 1,
                end_at_ms: 2,
                conditions: vec![v1::CalendarCondition { kind: 3, params: vec![20, 1] }],
                payload: vec![8, 1],
            }],
        };
        let keys = v1::RemoveCalendarEntriesRequest {
            region: String::new(),
            keys: vec![v1::CalendarKey {
                kind: v1::CalendarKind::BattlePassSeason as i32,
                id: 12,
            }],
        };

        let entry = calendar_entries(&request).entries.remove(0);
        let key = calendar_keys(&keys).keys.remove(0);

        assert_eq!((entry.kind, entry.id, entry.ref_id), (2, 900, 50));
        assert_eq!((entry.begin_ms, entry.end_ms), (1, 2));
        assert_eq!(entry.conditions[0].kind, 3);
        assert_eq!(entry.conditions[0].params, [20, 1]);
        assert_eq!(entry.payload, [8, 1]);
        assert_eq!((key.kind, key.id), (3, 12));
    }

    #[test]
    fn a_dead_op_shows_its_payload_size_and_times() {
        let op = DeadOfflineOp {
            uid: 1,
            seq: 4,
            kind: 6,
            payload: vec![0; 9],
            reason: "gone".to_owned(),
            created_at: 10,
            parked_at: 20,
            ..DeadOfflineOp::default()
        };

        let dead = dead_op(op);

        assert_eq!((dead.uid, dead.seq, dead.kind), (1, 4, 6));
        assert_eq!((dead.created_at_ms, dead.parked_at_ms), (10, 20));
        assert_eq!((dead.payload_bytes, dead.reason.as_str()), (9, "gone"));
    }

    #[test]
    fn proto_requests_become_their_gate_ops() {
        let remap_request = v1::RemapProtoRequest {
            region: String::new(),
            version: "v72".to_owned(),
            entries: vec![v1::ProtoRemapEntry {
                message: "SceneEntityInfo".to_owned(),
                field: "entity_id".to_owned(),
                number: 9,
            }],
        };
        let ProtoOp::Remap(sent) = remap(&remap_request) else {
            panic!("not a remap");
        };
        assert_eq!(sent.version, "v72");
        let entry = &sent.entries[0];
        assert_eq!(
            (entry.message.as_str(), entry.field.as_str(), entry.number),
            ("SceneEntityInfo", "entity_id", 9)
        );

        let version = v1::ProtoVersionRequest { region: String::new(), version: "v72".to_owned() };
        let clear = ProtoClearRemapsReq {
            version: "v72".to_owned(),
            ..ProtoClearRemapsReq::default()
        };
        assert_eq!(clear_remaps(&version), ProtoOp::ClearRemaps(clear));
        let load = v1::LoadProtoSchemaRequest {
            region: String::new(),
            version: "v72".to_owned(),
            dir: "/schemas".to_owned(),
        };
        let loaded = ProtoLoadSchemaReq {
            version: "v72".to_owned(),
            dir: "/schemas".to_owned(),
            ..ProtoLoadSchemaReq::default()
        };
        assert_eq!(load_schema(&load), ProtoOp::LoadSchema(loaded));
    }

    #[test]
    fn a_maintenance_window_parses_its_allowed_ips() {
        let request = v1::SetMaintenanceRequest {
            region: "east".to_owned(),
            begin: 10,
            end: 20,
            url: "https://status".to_owned(),
            message: "Patch".to_owned(),
            allow_ips: vec!["10.0.0.1".to_owned(), "::1".to_owned()],
        };

        let window = maintenance_window(&request, Locale::EnUs).unwrap();

        assert_eq!((window.begin_unix_secs, window.end_unix_secs), (10, 20));
        assert_eq!(
            (window.url.as_str(), window.message.as_str()),
            ("https://status", "Patch")
        );
        assert_eq!(
            window.allow_ips,
            [
                "10.0.0.1".parse::<std::net::IpAddr>().unwrap(),
                "::1".parse().unwrap()
            ]
        );

        let bad = v1::SetMaintenanceRequest { allow_ips: vec!["office".to_owned()], ..request };
        assert!(matches!(
            maintenance_window(&bad, Locale::EnUs),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn audit_reads_keep_their_filter_and_rows() {
        let filter = list_audit(v1::ListAuditRequest {
            since_ms: 1,
            until_ms: 2,
            caller: "token ops".to_owned(),
            target_uid: 7,
            limit: 5,
        });
        let row = audit_row(AuditEntry {
            id: 3,
            at_ms: 4,
            caller: "token ops".to_owned(),
            op: "kick".to_owned(),
            region: "dev".to_owned(),
            target_uid: 7,
            outcome: "ok".to_owned(),
            ..AuditEntry::default()
        });

        assert_eq!((filter.since_ms, filter.until_ms, filter.limit), (1, 2, 5));
        assert_eq!(
            (filter.caller.as_str(), filter.target_uid),
            ("token ops", 7)
        );
        assert_eq!((row.id, row.at_ms, row.target_uid), (3, 4, 7));
        assert_eq!(
            (row.op.as_str(), row.region.as_str(), row.outcome.as_str()),
            ("kick", "dev", "ok")
        );
    }

    #[test]
    fn an_audit_row_keeps_the_typed_and_the_canonical_line() {
        let row = audit_row(AuditEntry {
            line: "give 202 1".to_owned(),
            canonical_line: "give @100000001 202 1".to_owned(),
            ..AuditEntry::default()
        });

        assert_eq!(
            (row.line.as_str(), row.canonical_line.as_str()),
            ("give 202 1", "give @100000001 202 1")
        );
    }

    #[test]
    fn every_style_keeps_its_name_on_the_api() {
        let mut text = Text::new();
        for style in Style::ALL {
            text.push(style, style.name());
        }

        let line = styled_line(&StyledLine::from(&text));

        for (span, style) in line.spans.iter().zip(Style::ALL) {
            let named = span.style().as_str_name().to_ascii_lowercase();
            assert_eq!(named, format!("text_style_{}", style.name()), "{style:?}");
            assert_eq!(span.text, style.name());
        }
        assert_eq!(line.spans.len(), Style::ALL.len());
    }

    #[test]
    fn every_status_keeps_its_name_on_the_api() {
        let statuses = [
            Status::Success,
            Status::Info,
            Status::Warning,
            Status::Error,
        ];
        for status in statuses {
            let named = command_status(status).as_str_name().to_ascii_lowercase();
            assert_eq!(
                named,
                format!("command_status_{status:?}").to_ascii_lowercase()
            );
        }
    }

    #[test]
    fn suggestions_keep_their_range_items_and_hints() {
        let rsp = SuggestCommandRsp {
            start: 5,
            end: 7,
            items: vec![CommandSuggestion {
                insert: "\"Mystic Enhancement Ore\"".to_owned(),
                label: "Mystic Enhancement Ore".to_owned(),
                ..CommandSuggestion::default()
            }],
            hints: vec!["<count> (1 to 1,000,000)".to_owned()],
            ..SuggestCommandRsp::default()
        };

        let reply = suggestions(rsp);

        assert_eq!((reply.start, reply.end), (5, 7));
        assert_eq!(reply.items[0].label, "Mystic Enhancement Ore");
        assert_eq!(reply.hints, ["<count> (1 to 1,000,000)"]);
    }

    #[test]
    fn a_bulk_replace_keeps_both_sets() {
        let replace = replace_permissions(v1::ReplacePermissionsRequest {
            from: "command.give".to_owned(),
            to: "command.*".to_owned(),
        });

        assert_eq!(
            (replace.from.as_str(), replace.to.as_str()),
            ("command.give", "command.*")
        );
    }
}
