//! The mail glue: the `SendMail` and `SendOverflowMail` executors and the offline `SendMail` relay.

use std::time::Duration;

use open_shen_common::proto::{
    MailAttachment as AttachmentBin, MailBody, MailImportance as ImportanceBin, MailTemplate,
    MailText, mail_body,
};
use open_shen_data::{DataVersion, OfflineOpRow, OfflineOpSeq};
use open_shen_ecs::prelude::{Component, GameData, PlayerIndex, Registrar, World};
use open_shen_feature_mail::cache::MailboxCache;
use open_shen_feature_mail::system::{MailSettings, overflow_mails};
use open_shen_player_core::intent::{
    MailAttachment, MailContent, MailImportance, OutgoingMail, SendKeyedMail, SendMail,
    SendOverflowMail,
};
use open_shen_player_core::item;
use open_shen_proto::game::ActionReasonType;
use open_shen_protobuf::Message;
use open_shen_resources::ResourcePack;
use open_shen_resources::formula::reward::{self, RewardError};
use open_shen_transport::catalogue::{dbgate, multi};
use open_shen_transport::proto::{
    AppendOfflineOpReq, AppendResult, OfflineOp, SendMail as SendMailOp, SendMailReq, offline_op,
};
use open_shen_transport::{BrokerError, Context, FailStatus};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, RewardId, Uid};
use tracing::{debug, error, warn};

use super::{ServerCalls, calls};
use crate::config::{FirstLoginMail, MailSection, MailTextSection};
use crate::login::LoginInfo;
use crate::runtime::{RuntimeEnv, defer};
use crate::save::SaveVersions;
use crate::save::offline::{OfflineOpKind, deliver_offline_ops};

/// With pauses doubling from 1 s to 30 s, about a minute and a half of dbgate outage.
const APPEND_TRIES: u32 = 8;
const APPEND_PAUSE: Duration = Duration::from_secs(1);
const APPEND_PAUSE_CAP: Duration = Duration::from_secs(30);

/// What multi made of a relayed `SendMail` op.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Relayed {
    /// Inserted now or by an earlier relay of the same seq.
    Inserted,
    /// Definitely not inserted; the op parks with this reason.
    Refused(String),
    /// Maybe not inserted; the cursor holds and a retry relays it again.
    Held(String),
}

pub(crate) fn register(r: &mut Registrar) {
    r.on_intent(send_mail);
    r.on_intent(send_keyed_mail);
    r.on_intent(send_overflow_mail);
    super::mailbox::register(r);
}

/// Runtime only: mails queued in a new player's first session, which repeats until a save lands.
#[derive(Component, Default)]
struct UnsavedMails(u64);

fn send_mail(world: &mut World, mut intent: SendMail) {
    let data = world.resource::<GameData>().0.clone();
    template_expiry_and_star(&data, &mut intent.mail);
    if let Err(error) = attach_checked_reward(world, &data, intent.to, &mut intent.mail) {
        return warn!("template mail to {} dropped: {error}", intent.to);
    }

    let mail = mail_body(&intent.mail);
    let op = send_mail_op(mail.clone());
    if let Some(request_id) = unsaved_request(world, intent.to, &op) {
        return queue(world, intent.to, op, Some(request_id));
    }
    if !intent.mail.items.is_empty() {
        return queue(world, intent.to, op, None);
    }

    defer(world, move |cx| {
        let (env, calls) = (cx.env().clone(), calls(cx.world));
        cx.env().login.spawn(send_now(env, calls, intent.to, mail));
    });
}

fn send_keyed_mail(world: &mut World, mut intent: SendKeyedMail) {
    let data = world.resource::<GameData>().0.clone();
    template_expiry_and_star(&data, &mut intent.mail);
    if let Err(error) = attach_checked_reward(world, &data, intent.to, &mut intent.mail) {
        return warn!("keyed mail to {} dropped: {error}", intent.to);
    }

    let op = send_mail_op(mail_body(&intent.mail));
    queue(world, intent.to, op, Some(intent.key));
}

/// A first login before the first save repeats its mails, so dbgate sees the same request ids.
fn unsaved_request(world: &mut World, uid: Uid, op: &OfflineOp) -> Option<u64> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    // A submitted save is not a landed one, so the whole first session counts as unsaved.
    let is_new = world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.is_new);
    let never_saved = world
        .get::<SaveVersions>(player)
        .is_some_and(|versions| versions.player == DataVersion(0));
    if !is_new && !never_saved {
        return None;
    }

    let mut entity = world.entity_mut(player);
    let ordinal = entity.get::<UnsavedMails>().map_or(0, |sent| sent.0);
    entity.insert(UnsavedMails(ordinal + 1));
    Some(unsaved_request_id(ordinal, &op.encode_to_vec()))
}

/// Without feature-mail's settings in the world, its default overflow text goes out.
fn send_overflow_mail(world: &mut World, intent: SendOverflowMail) {
    let settings = world
        .get_resource::<MailSettings>()
        .cloned()
        .unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    for mail in overflow_outgoing(&data, &settings, &intent) {
        queue(world, intent.uid, send_mail_op(mail_body(&mail)), None);
    }
}

/// Official `grantRewardsOrSendMail` mails by `addExcelMail`, so a named row sets expiry and star.
fn overflow_outgoing(
    data: &ResourcePack,
    settings: &MailSettings,
    intent: &SendOverflowMail,
) -> Vec<OutgoingMail> {
    let mut mails = overflow_mails(settings, intent);
    for mail in &mut mails {
        template_expiry_and_star(data, mail);
    }
    mails
}

/// Best effort: a mail without items is logged and dropped when multi can't take it.
async fn send_now(env: RuntimeEnv, calls: ServerCalls, to: Uid, mail: MailBody) {
    let title = title(&mail);
    let request = SendMailReq {
        to_uid: to.0,
        mail: Some(mail),
        ..SendMailReq::default()
    };
    match send(&calls, to, &request).await {
        Ok(retcode) if retcode == Retcode::SUCC => {}
        Ok(retcode) => return warn!("mail {title:?} to {to} refused: {}", retcode_name(retcode)),
        Err(error) => return warn!("mail {title:?} to {to} not sent: {error}"),
    }

    // Multi's own push may have raced a login, so a player here refetches.
    if let Some(world) = env.login.locator.world_of(to)
        && let Err(error) = world.run(move |cx| refetch_here(cx.world, to)).await
    {
        warn!("mailbox refetch of {to} dropped: {error}");
    }
}

/// Official `addExcelMail`: the row's `expireDays` unless the sender named one, starred by `isStar`.
fn template_expiry_and_star(data: &ResourcePack, mail: &mut OutgoingMail) {
    let MailContent::Template { config_id, .. } = mail.content else {
        return;
    };
    let Some(row) = data.drops().mails.get(config_id) else {
        return;
    };

    mail.expire_days = mail.expire_days.or(Some(row.expire_days));
    if row.is_star {
        mail.importance = MailImportance::Starred;
    }
}

/// Official `addExcelMailAndTryAttachRewardWhenAvailable`: an unknown or refused reward drops it.
fn attach_checked_reward(
    world: &mut World,
    data: &ResourcePack,
    to: Uid,
    mail: &mut OutgoingMail,
) -> Result<(), String> {
    let attached = attach_template_reward(data, mail).map_err(|error| error.to_string())?;
    let Some(reward) = attached else {
        return Ok(());
    };
    if !reward_admitted(world, to, reward, mail.item_limit) {
        return Err(format!("reward {reward} refused by its output limits"));
    }

    Ok(())
}

/// Official `checkAndRecordBeforeReward`; a receiver in another world has no counts here.
fn reward_admitted(world: &mut World, to: Uid, reward: RewardId, limit: ItemLimitType) -> bool {
    let Some(player) = world.resource::<PlayerIndex>().get(to) else {
        return true;
    };

    item::check_and_record_reward(world, player, reward, limit)
}

/// The reward the template's row attaches; a missing reward row refuses the mail.
fn attach_template_reward(
    data: &ResourcePack,
    mail: &mut OutgoingMail,
) -> Result<Option<RewardId>, RewardError> {
    let MailContent::Template { config_id, .. } = mail.content else {
        return Ok(None);
    };
    let row = data.drops().mails.get(config_id);
    let reward = row.map_or(RewardId(0), |row| row.reward_id);
    if !mail.items.is_empty() || reward == RewardId(0) {
        return Ok(None);
    }

    let items = reward::items(data, reward)?;
    mail.items = items
        .into_iter()
        .map(|line| MailAttachment {
            item: line.item,
            count: line.count,
            level: 0,
            promote_level: 0,
        })
        .collect();

    Ok(Some(reward))
}

fn send_mail_op(mail: MailBody) -> OfflineOp {
    let send = SendMailOp {
        mail: Some(mail),
        ..SendMailOp::default()
    };
    OfflineOp {
        op: Some(offline_op::Op::SendMail(send)),
        ..OfflineOp::default()
    }
}

/// Appends straight through dbgate, not multi, so a multi outage cannot lose the mail.
fn queue(world: &mut World, to: Uid, op: OfflineOp, request_id: Option<u64>) {
    let request_id = request_id.unwrap_or_else(|| rand::random::<u64>().max(1));
    defer(world, move |cx| {
        let env = cx.env().clone();
        cx.env().login.spawn(append(env, to, op, request_id));
    });
}

/// Retries a failed call under one request id, which dbgate answers `DUPLICATE` once stored.
async fn append(env: RuntimeEnv, to: Uid, op: OfflineOp, request_id: u64) {
    let request = AppendOfflineOpReq {
        uid: to.0,
        kind: OfflineOpKind::SendMail as u32,
        payload: op.encode_to_vec(),
        request_id,
        ..AppendOfflineOpReq::default()
    };
    let route = env.broker.route(&dbgate::OFFLINE_OP_APPEND);
    let context = Context::for_player(to);
    let mut tries = 1;
    let mut pause = APPEND_PAUSE;
    let failure = loop {
        match env.broker.request(&route, &request, &context).await {
            Err(error) if retryable(&error) && tries < APPEND_TRIES => {
                debug!("append of a mail to {to} failed, try {tries}: {error}");
                tries += 1;

                let stopping = env.login.stopping();
                tokio::select! {
                    () = tokio::time::sleep(pause) => {}
                    () = stopping.cancelled() => {}
                }

                // Shutdown waits for this task before any player save, so one last try.
                if stopping.is_cancelled() {
                    tries = APPEND_TRIES;
                }
                pause = (pause * 2).min(APPEND_PAUSE_CAP);
            }
            Err(error) => break error.to_string(),
            Ok(rsp) if rsp.retcode != Retcode::SUCC.0 => {
                break format!("dbgate answered retcode {}", rsp.retcode);
            }
            Ok(rsp) if matches!(rsp.result, AppendResult::APPENDED | AppendResult::DUPLICATE) => {
                return deliver_offline_ops(env, to, OfflineOpSeq(rsp.seq)).await;
            }
            Ok(rsp) => break format!("dbgate answered {:?}", rsp.result),
        }
    };

    let mail = match &op.op {
        Some(offline_op::Op::SendMail(send)) => send.mail.as_ref(),
        _ => None,
    };
    let items = mail.map(|mail| mail.items.as_slice()).unwrap_or_default();
    let title = mail.map(title).unwrap_or_default();
    error!("mail {title:?} to {to} lost with its items {items:?}: {failure}");
}

/// A dbgate restarting or a database error, which a later try may get past.
fn retryable(error: &BrokerError) -> bool {
    match error {
        BrokerError::Timeout { .. } | BrokerError::NoResponders { .. } => true,
        BrokerError::Remote { status, .. } => {
            matches!(status, FailStatus::Unavailable | FailStatus::Internal)
        }
        _ => false,
    }
}

/// Sends a queued `SendMail` op to the recipient's multi partition as that op's seq.
pub(crate) async fn relay(calls: &ServerCalls, uid: Uid, row: &OfflineOpRow) -> Relayed {
    let mail = match OfflineOp::decode(&row.payload) {
        Ok(OfflineOp {
            op: Some(offline_op::Op::SendMail(send)),
            ..
        }) => send.mail,
        Ok(op) => return Relayed::Refused(format!("kind 4 carries {:?}", op.op)),
        Err(error) => return Relayed::Refused(format!("payload does not decode: {error}")),
    };
    let request = SendMailReq {
        to_uid: uid.0,
        mail,
        from_offline_op_seq: row.seq.0,
        ..SendMailReq::default()
    };

    match send(calls, uid, &request).await {
        Ok(retcode) if retcode == Retcode::SUCC => Relayed::Inserted,
        Ok(retcode) if refuses(retcode) => {
            Relayed::Refused(format!("multi refused the mail: {}", retcode_name(retcode)))
        }
        Ok(retcode) => Relayed::Held(format!("multi answered {}", retcode_name(retcode))),
        Err(error) => Relayed::Held(error),
    }
}

async fn send(calls: &ServerCalls, to: Uid, request: &SendMailReq) -> Result<Retcode, String> {
    let sent = calls.request(to, &multi::MAIL_SEND, request).await;
    sent.map(|rsp| Retcode(rsp.retcode))
}

/// Refetches `uid`'s mailbox when they are here with the mail plugin's cache.
pub(crate) fn refetch_here(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if world.get::<MailboxCache>(player).is_some() {
        open_shen_feature_mail::reply::refetch(world, player);
    }
}

/// The generated enum has no lookup by name; its numbers stay below 10 000.
pub(crate) fn reason_named(name: &str) -> Option<ActionReasonType> {
    (0..10_000)
        .map(ActionReasonType)
        .find(|reason| reason.name() == Some(name))
}

/// `[game.mail]` as the world resource; `load_config` already refused what this can't read.
pub(crate) fn settings(section: &MailSection) -> MailSettings {
    let defaults = MailSettings::default();
    let overflow_by_reason = section
        .overflow_by_reason
        .iter()
        .filter_map(|(name, &config_id)| Some((reason_named(name)?, template(config_id))))
        .collect();

    MailSettings {
        first_login: section.first_login.iter().map(first_login_mail).collect(),
        overflow: section.overflow.as_ref().map_or(defaults.overflow, text),
        overflow_by_reason,
        overflow_expire_days: section.overflow_expire_days,
    }
}

fn first_login_mail(mail: &FirstLoginMail) -> OutgoingMail {
    let content = match &mail.text {
        Some(section) => text(section),
        None => template(mail.template.unwrap_or_default()),
    };
    let items = mail
        .items
        .iter()
        .map(|line| MailAttachment {
            item: ItemId(line.item),
            count: line.count,
            level: 0,
            promote_level: 0,
        })
        .collect();

    OutgoingMail {
        content,
        items,
        expire_days: mail.expire_days,
        importance: MailImportance::Normal,
        reason: ActionReasonType::NONE,
        item_limit: ItemLimitType::NONE,
    }
}

fn text(section: &MailTextSection) -> MailContent {
    MailContent::Text {
        title: section.title.clone(),
        content: section.content.clone(),
        sender: section.sender.clone(),
    }
}

fn template(config_id: u32) -> MailContent {
    MailContent::Template {
        config_id,
        arguments: Vec::new(),
    }
}

/// Multi's `MailBody`; `expire_days` 0 is the template's or multi's default.
fn mail_body(mail: &OutgoingMail) -> MailBody {
    let content = match &mail.content {
        MailContent::Template {
            config_id,
            arguments,
        } => mail_body::Content::Template(MailTemplate {
            config_id: *config_id,
            arguments: arguments.clone(),
            ..MailTemplate::default()
        }),
        MailContent::Text {
            title,
            content,
            sender,
        } => mail_body::Content::Text(MailText {
            title: title.clone(),
            content: content.clone(),
            sender: sender.clone(),
            ..MailText::default()
        }),
    };
    let importance = match mail.importance {
        MailImportance::Normal => ImportanceBin::NORMAL,
        MailImportance::Starred => ImportanceBin::STARRED,
    };

    MailBody {
        content: Some(content),
        items: mail.items.iter().map(attachment).collect(),
        expire_days: mail.expire_days.unwrap_or_default(),
        importance,
        item_limit_type: mail.item_limit.0,
        reason_type: mail.reason.0 as u32,
        ..MailBody::default()
    }
}

fn attachment(item: &MailAttachment) -> AttachmentBin {
    let count = ItemCount {
        item: item.item,
        count: item.count,
    };
    AttachmentBin {
        item: Some(count.into()),
        level: item.level,
        promote_level: item.promote_level,
        ..AttachmentBin::default()
    }
}

fn title(mail: &MailBody) -> String {
    match &mail.content {
        Some(mail_body::Content::Text(text)) => text.title.clone(),
        Some(mail_body::Content::Template(template)) => format!("template {}", template.config_id),
        None => String::new(),
    }
}

/// FNV-1a over the ordinal and the payload, stable across builds as `DefaultHasher` is not.
fn unsaved_request_id(ordinal: u64, payload: &[u8]) -> u64 {
    let bytes = ordinal
        .to_le_bytes()
        .into_iter()
        .chain(payload.iter().copied());
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    hash.max(1)
}

/// 036's retcodes no resend can fix; not `PLAYER_NOT_EXIST`, the owner here is just unsaved yet.
fn refuses(retcode: Retcode) -> bool {
    [
        Retcode::MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH,
        Retcode::MAIL_ITEM_NUM_EXCEED,
        Retcode::MAIL_TITLE_LEN_EXCEED,
        Retcode::MAIL_CONTENT_LEN_EXCEED,
        Retcode::MAIL_SENDER_LEN_EXCEED,
    ]
    .contains(&retcode)
}

fn retcode_name(retcode: Retcode) -> String {
    let known = Retcode::KNOWN.iter().find(|(_, known)| *known == retcode);
    match known {
        Some((name, _)) => format!("{name} ({})", retcode.0),
        None => format!("retcode {}", retcode.0),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{Plugin, Registry, WallClock, request, spawn_player};
    use open_shen_player_core::basic::daily::DailyRules;
    use open_shen_resources::{
        ConstValueRow, ConstValues, DropCountLimits, DropTables, ItemTables, MailRow,
        RewardControlRow, RewardRow, Table,
    };
    use open_shen_transport::proto::{AppendOfflineOpRsp, SendMailRsp};
    use open_shen_types::{ItemLimitType, UnixMillis};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::LoginKind;
    use crate::runtime::testing::{Harness, Multi, until, within};
    use crate::save::offline::tests::{UID, answer_park, grant_op, grant_table, row, state};

    const MAIL_GLUE: Plugin = Plugin {
        name: "test-mail-glue",
        api: 1,
        build: register,
    };

    fn mail_registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(MAIL_GLUE);
        registrar.finish().unwrap()
    }

    fn outgoing(items: &[(u32, u32)]) -> OutgoingMail {
        OutgoingMail {
            content: MailContent::Text {
                title: "Welcome".to_owned(),
                content: "Hi".to_owned(),
                sender: "Paimon".to_owned(),
            },
            items: items
                .iter()
                .map(|&(item, count)| MailAttachment {
                    item: ItemId(item),
                    count,
                    level: 0,
                    promote_level: 0,
                })
                .collect(),
            expire_days: Some(7),
            importance: MailImportance::Normal,
            reason: ActionReasonType::NONE,
            item_limit: ItemLimitType::NONE,
        }
    }

    #[test]
    fn a_mail_body_carries_the_reason_and_item_limit_its_claim_grants_under() {
        let mail = OutgoingMail {
            reason: ActionReasonType::ACTIVITY_COND,
            item_limit: ItemLimitType::ACTIVITY_CONDITION_MAIL_REWARD,
            ..outgoing(&[(104_001, 3)])
        };

        let body = mail_body(&mail);

        assert_eq!(body.reason_type, ActionReasonType::ACTIVITY_COND.0 as u32);
        assert_eq!(body.item_limit_type, 1509);
    }

    fn queued_mail_op() -> OfflineOp {
        send_mail_op(mail_body(&outgoing(&[(104_001, 3)])))
    }

    async fn harness() -> Harness {
        let login_save = LoginSaveConfig::default();
        Harness::with_offline_ops(mail_registry(), login_save, grant_table()).await
    }

    async fn log_in(harness: &mut Harness, ops: &[OfflineOpRow]) {
        harness.dbgate.queue_offline_ops(ops);
        harness.log_in_new(7, UID).await;
        until(|| harness.dbgate.lists() == 2).await;
    }

    /// A logged-in player with `ops` queued and multi already up.
    async fn logged_in(ops: &[OfflineOpRow]) -> (Harness, Multi) {
        let mut harness = harness().await;
        let multi = harness.multi().await;
        log_in(&mut harness, ops).await;
        (harness, multi)
    }

    async fn push(harness: &Harness, intent: impl open_shen_ecs::prelude::Intent) {
        let pushed = move |cx: &mut crate::runtime::WorldCx<'_>| request(cx.world, intent);
        harness.world(UID).run(pushed).await.unwrap();
    }

    fn answered(retcode: Retcode) -> SendMailRsp {
        SendMailRsp {
            retcode: retcode.0,
            ..SendMailRsp::default()
        }
    }

    async fn reaches(harness: &Harness, expected: (u32, OfflineOpSeq)) {
        within(async {
            while state(harness).await != expected {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_mail_with_items_is_appended_to_the_queue_not_sent() {
        let (mut harness, mut multi) = logged_in(&[]).await;
        let mail = outgoing(&[(104_001, 3), (104_002, 1)]);

        push(&harness, SendMail { to: Uid(UID), mail }).await;

        let append = harness.dbgate.next_append().await.message;
        assert_eq!(
            (append.uid, append.kind),
            (UID, OfflineOpKind::SendMail as u32)
        );
        assert_ne!(append.request_id, 0);
        let op = OfflineOp::decode(&append.payload).unwrap();
        let Some(offline_op::Op::SendMail(send)) = op.op else {
            panic!("a SendMail op expected, got {op:?}");
        };
        let body = send.mail.unwrap();
        assert_eq!((body.items.len(), body.expire_days), (2, 7));
        assert_eq!(title(&body), "Welcome");
        multi.no_send().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_keyed_mail_is_appended_under_its_key_also_in_an_unsaved_session() {
        let (mut harness, _multi) = logged_in(&[]).await;
        let mail = SendKeyedMail {
            to: Uid(UID),
            mail: outgoing(&[]),
            key: 42,
        };

        push(&harness, mail).await;

        let append = harness.dbgate.next_append().await.message;
        assert_eq!((append.uid, append.request_id), (UID, 42));
        let op = OfflineOp::decode(&append.payload).unwrap();
        assert!(matches!(op.op, Some(offline_op::Op::SendMail(_))));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_append_dbgate_fails_is_sent_again_under_the_same_request_id() {
        let (mut harness, _multi) = logged_in(&[]).await;
        push(
            &harness,
            SendMail {
                to: Uid(UID),
                mail: outgoing(&[(104_001, 1)]),
            },
        )
        .await;

        let first = harness.dbgate.next_append().await;
        let request_id = first.message.request_id;
        first
            .fail(FailStatus::Unavailable, "restarting")
            .await
            .unwrap();
        let second = harness.dbgate.next_append().await;
        assert_eq!(second.message.request_id, request_id);
        second.fail(FailStatus::Internal, "pool").await.unwrap();
        let third = harness.dbgate.next_append().await;
        assert_eq!(third.message.request_id, request_id);
        harness.shutdown().await;
    }

    fn save_now(cx: &mut crate::runtime::WorldCx<'_>) {
        crate::save::save_now(cx, Uid(UID));
    }

    /// Saved, then logged in again: a later session is not new.
    fn later_session(cx: &mut crate::runtime::WorldCx<'_>) {
        save_now(cx);
        let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
        let info = LoginInfo {
            kind: LoginKind::Fresh,
            is_new: false,
        };
        cx.world.entity_mut(player).insert(info);
    }

    #[tokio::test(start_paused = true)]
    async fn a_mail_without_items_is_sent_straight_to_multi() {
        let (mut harness, mut multi) = logged_in(&[]).await;
        harness.world(UID).run(later_session).await.unwrap();

        push(
            &harness,
            SendMail {
                to: Uid(UID),
                mail: outgoing(&[]),
            },
        )
        .await;

        let send = multi.next_send().await;
        assert_eq!(send.message.to_uid, UID);
        assert_eq!(send.message.from_offline_op_seq, 0);
        assert_eq!(title(send.message.mail.as_ref().unwrap()), "Welcome");
        send.reply(&answered(Retcode::SUCC)).await.unwrap();
        harness.dbgate.no_append().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_overflow_of_sixty_item_kinds_appends_two_mails() {
        let (mut harness, _multi) = logged_in(&[]).await;
        let items = (1..=60)
            .map(|id| ItemCount {
                item: ItemId(104_000 + id),
                count: 1,
            })
            .collect();
        let overflow = SendOverflowMail {
            uid: Uid(UID),
            items,
            reason: ActionReasonType::GM,
            item_limit: ItemLimitType::NONE,
            mail_config_id: 0,
        };

        push(&harness, overflow).await;

        let mut sizes = Vec::new();
        for _ in 0..2 {
            let append = harness.dbgate.next_append().await.message;
            let op = OfflineOp::decode(&append.payload).unwrap();
            let Some(offline_op::Op::SendMail(send)) = op.op else {
                panic!("a SendMail op expected, got {op:?}");
            };
            sizes.push(send.mail.unwrap().items.len());
        }
        sizes.sort_unstable();
        assert_eq!(sizes, [10, 50]);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_overflow_mail_keeps_the_item_limit_type_and_reason_of_its_grant() {
        let (mut harness, _multi) = logged_in(&[]).await;
        let overflow = SendOverflowMail {
            uid: Uid(UID),
            items: vec![ItemCount {
                item: ItemId(104_001),
                count: 1,
            }],
            reason: ActionReasonType::GM,
            item_limit: ItemLimitType::BLOSSOM_CHEST_DROP,
            mail_config_id: 0,
        };

        push(&harness, overflow).await;

        let append = harness.dbgate.next_append().await.message;
        let op = OfflineOp::decode(&append.payload).unwrap();
        let Some(offline_op::Op::SendMail(send)) = op.op else {
            panic!("a SendMail op expected, got {op:?}");
        };
        let mail = send.mail.unwrap();
        assert_eq!(mail.item_limit_type, 56);
        assert_eq!(mail.reason_type, ActionReasonType::GM.0 as u32);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_appended_mail_for_a_player_here_is_relayed_at_once() {
        let (mut harness, mut multi) = logged_in(&[]).await;
        push(
            &harness,
            SendMail {
                to: Uid(UID),
                mail: outgoing(&[(104_001, 1)]),
            },
        )
        .await;

        let append = harness.dbgate.next_append().await;
        let queued = OfflineOp::decode(&append.message.payload).unwrap();
        harness.dbgate.queue_offline_ops(&[row(1, &queued)]);
        let appended = AppendOfflineOpRsp {
            retcode: Retcode::SUCC.0,
            seq: 1,
            result: AppendResult::APPENDED,
            ..AppendOfflineOpRsp::default()
        };
        append.reply(&appended).await.unwrap();

        let send = multi.next_send().await;
        assert_eq!(send.message.from_offline_op_seq, 1);
        send.reply(&answered(Retcode::SUCC)).await.unwrap();
        reaches(&harness, (0, OfflineOpSeq(1))).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_send_mail_op_waits_for_multi_before_the_cursor_moves() {
        let ops = [row(1, &queued_mail_op()), row(2, &grant_op(3, 0))];
        let (harness, mut multi) = logged_in(&ops).await;

        let send = multi.next_send().await;
        assert_eq!(
            (send.message.to_uid, send.message.from_offline_op_seq),
            (UID, 1)
        );
        assert_eq!(send.message.mail, send_mail_op_body());
        assert_eq!(state(&harness).await, (0, OfflineOpSeq(0)));

        send.reply(&answered(Retcode::SUCC)).await.unwrap();
        reaches(&harness, (3, OfflineOpSeq(2))).await;
        harness.shutdown().await;
    }

    fn send_mail_op_body() -> Option<MailBody> {
        match queued_mail_op().op {
            Some(offline_op::Op::SendMail(send)) => send.mail,
            _ => None,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn multi_down_leaves_the_op_queued_and_the_retry_inserts_it_once() {
        let mut harness = harness().await;
        log_in(&mut harness, &[row(1, &queued_mail_op())]).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(state(&harness).await, (0, OfflineOpSeq(0)));

        let mut multi = harness.multi().await;
        multi.no_send().await;
        tokio::time::sleep(Duration::from_secs(60)).await;

        let send = multi.next_send().await;
        assert_eq!(send.message.from_offline_op_seq, 1);
        send.reply(&answered(Retcode::SUCC)).await.unwrap();
        reaches(&harness, (0, OfflineOpSeq(1))).await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        multi.no_send().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_mailbox_parks_the_op_with_its_retcode() {
        let ops = [row(1, &queued_mail_op()), row(2, &grant_op(3, 0))];
        let (mut harness, mut multi) = logged_in(&ops).await;

        let send = multi.next_send().await;
        let full = Retcode::MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH;
        send.reply(&answered(full)).await.unwrap();

        let park = answer_park(&mut harness, Retcode::SUCC).await;
        assert_eq!((park.seq, park.kind), (1, OfflineOpKind::SendMail as u32));
        assert!(
            park.reason.contains("MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH"),
            "{}",
            park.reason
        );
        reaches(&harness, (3, OfflineOpSeq(2))).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_mail_to_a_player_never_saved_is_appended_under_a_repeatable_request_id() {
        let (mut harness, mut multi) = logged_in(&[]).await;
        let mail = outgoing(&[]);

        push(
            &harness,
            SendMail {
                to: Uid(UID),
                mail: mail.clone(),
            },
        )
        .await;

        let append = harness.dbgate.next_append().await.message;
        let op = send_mail_op(mail_body(&mail));
        assert_eq!(append.payload, op.encode_to_vec());
        assert_eq!(append.request_id, unsaved_request_id(0, &append.payload));
        multi.no_send().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_mail_to_a_new_player_whose_first_save_is_unacked_is_appended() {
        let (mut harness, mut multi) = logged_in(&[]).await;
        harness.world(UID).run(save_now).await.unwrap();

        push(
            &harness,
            SendMail {
                to: Uid(UID),
                mail: outgoing(&[]),
            },
        )
        .await;

        let append = harness.dbgate.next_append().await.message;
        assert_eq!(append.request_id, unsaved_request_id(0, &append.payload));
        multi.no_send().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_shutdown_cuts_the_append_retries_to_one_last_try() {
        let (mut harness, _multi) = logged_in(&[]).await;
        push(
            &harness,
            SendMail {
                to: Uid(UID),
                mail: outgoing(&[(104_001, 1)]),
            },
        )
        .await;
        let first = harness.dbgate.next_append().await;

        let env = harness.env.clone();
        let stop = tokio::spawn(async move { env.login.stop().await });
        first
            .fail(FailStatus::Unavailable, "restarting")
            .await
            .unwrap();
        let last = harness.dbgate.next_append().await;
        last.fail(FailStatus::Unavailable, "restarting")
            .await
            .unwrap();

        tokio::time::sleep(Duration::from_secs(60)).await;
        harness.dbgate.no_append().await;
        stop.abort();
        harness.shutdown().await;
    }

    #[test]
    fn unsaved_request_ids_repeat_for_the_same_mail_and_differ_otherwise() {
        let id = unsaved_request_id(0, b"welcome");

        assert_eq!(id, unsaved_request_id(0, b"welcome"));
        assert_ne!(id, unsaved_request_id(1, b"welcome"));
        assert_ne!(id, unsaved_request_id(0, b"tips"));
        assert_ne!(id, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn player_not_exist_from_multi_holds_the_op_for_a_retry() {
        let ops = [row(1, &queued_mail_op())];
        let (mut harness, mut multi) = logged_in(&ops).await;

        let send = multi.next_send().await;
        send.reply(&answered(Retcode::PLAYER_NOT_EXIST))
            .await
            .unwrap();

        harness.dbgate.no_park().await;
        assert_eq!(state(&harness).await, (0, OfflineOpSeq(0)));
        tokio::time::sleep(Duration::from_secs(61)).await;
        let again = multi.next_send().await;
        assert_eq!(again.message.from_offline_op_seq, 1);
        harness.shutdown().await;
    }

    #[test]
    fn first_login_mails_read_from_the_config_section() {
        let section = MailSection {
            first_login: vec![FirstLoginMail {
                text: None,
                template: Some(1002),
                items: vec![crate::config::MailItemLine {
                    item: 201,
                    count: 1600,
                }],
                expire_days: None,
            }],
            overflow_by_reason: [("GACHA".to_owned(), 1001)].into(),
            ..MailSection::default()
        };

        let settings = settings(&section);

        assert_eq!(settings.first_login[0].content, template(1002));
        assert_eq!(settings.first_login[0].items[0].count, 1600);
        assert_eq!(
            settings.overflow_by_reason[&ActionReasonType::GACHA],
            template(1001)
        );
        assert_eq!(settings.overflow, MailSettings::default().overflow);
    }

    const STARRED_TEMPLATE: u32 = 9;

    fn reward_pack(mails: &[(u32, u32)], rewards: &[(u32, &[(u32, u32)])]) -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_drops(reward_tables(mails, rewards));
        pack
    }

    fn reward_tables(mails: &[(u32, u32)], rewards: &[(u32, &[(u32, u32)])]) -> DropTables {
        let mails = mails.iter().map(|&(id, reward)| MailRow {
            id,
            reward_id: RewardId(reward),
            expire_days: 3,
            is_star: id == STARRED_TEMPLATE,
        });
        let rewards = rewards.iter().map(|&(id, lines)| RewardRow {
            reward_id: RewardId(id),
            reward_item_list: lines
                .iter()
                .map(|&(item, count)| ItemCount {
                    item: ItemId(item),
                    count,
                })
                .collect(),
        });

        DropTables {
            mails: Table::from_rows("mails", mails.collect()).unwrap(),
            rewards: Table::from_rows("rewards", rewards.collect()).unwrap(),
            ..DropTables::default()
        }
    }

    fn templated(config_id: u32, items: &[(u32, u32)]) -> OutgoingMail {
        OutgoingMail {
            content: template(config_id),
            ..outgoing(items)
        }
    }

    fn counted(mail: &OutgoingMail) -> Vec<(u32, u32)> {
        mail.items
            .iter()
            .map(|item| (item.item.0, item.count))
            .collect()
    }

    #[test]
    fn an_item_less_template_mail_takes_its_rows_reward() {
        let pack = reward_pack(&[(84, 240_003)], &[(240_003, &[(202, 1000), (104_001, 2)])]);
        let mut mail = templated(84, &[]);

        attach_template_reward(&pack, &mut mail).unwrap();

        assert_eq!(counted(&mail), [(202, 1000), (104_001, 2)]);
    }

    #[test]
    fn a_template_without_a_reward_or_a_row_stays_empty() {
        let pack = reward_pack(&[(1, 0)], &[]);
        let mut rewardless = templated(1, &[]);
        let mut unknown = templated(2, &[]);

        attach_template_reward(&pack, &mut rewardless).unwrap();
        attach_template_reward(&pack, &mut unknown).unwrap();

        assert!(rewardless.items.is_empty());
        assert!(unknown.items.is_empty());
    }

    #[test]
    fn a_template_mail_sent_with_items_keeps_them_over_the_reward() {
        let pack = reward_pack(&[(84, 240_003)], &[(240_003, &[(202, 1000)])]);
        let mut mail = templated(84, &[(201, 60)]);

        attach_template_reward(&pack, &mut mail).unwrap();

        assert_eq!(counted(&mail), [(201, 60)]);
    }

    #[test]
    fn a_template_reward_without_its_reward_row_refuses_the_mail() {
        let pack = reward_pack(&[(84, 240_003)], &[]);
        let mut mail = templated(84, &[]);

        let refused = attach_template_reward(&pack, &mut mail);

        assert_eq!(refused, Err(RewardError::Unknown(RewardId(240_003))));
    }

    /// One mail a lifetime of reward 240003, with the output control switch on.
    fn counted_world() -> World {
        let control = RewardControlRow {
            reward_id: RewardId(240_003),
            count_limits: DropCountLimits {
                history: Some(1),
                ..DropCountLimits::default()
            },
            ..RewardControlRow::default()
        };
        let drops = DropTables {
            reward_controls: Table::from_rows("reward_controls", vec![control]).unwrap(),
            ..reward_tables(&[(84, 240_003)], &[(240_003, &[(202, 1000)])])
        };
        let switch = ConstValueRow {
            name: "CONST_VALUE_OUTPUT_CONTROL_SWITCH".to_owned(),
            value: vec!["1".to_owned()],
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_drops(drops);
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", vec![switch]).unwrap(),
            ..ItemTables::default()
        });

        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.insert_resource(DailyRules::default());
        spawn_player(&mut world, Uid(UID)).unwrap();

        world
    }

    #[test]
    fn a_template_reward_past_its_output_limit_drops_the_mail() {
        let mut world = counted_world();
        let data = world.resource::<GameData>().0.clone();
        let limit = ItemLimitType::ACTIVITY_CONDITION_MAIL_REWARD;
        let mut first = OutgoingMail {
            item_limit: limit,
            ..templated(84, &[])
        };
        let mut second = first.clone();

        let kept = attach_checked_reward(&mut world, &data, Uid(UID), &mut first);
        let refused = attach_checked_reward(&mut world, &data, Uid(UID), &mut second);

        assert_eq!(kept, Ok(()));
        assert_eq!(counted(&first), [(202, 1000)]);
        assert!(refused.is_err());
    }

    #[test]
    fn a_template_reward_for_a_receiver_in_another_world_is_not_counted_here() {
        let mut world = counted_world();
        let data = world.resource::<GameData>().0.clone();
        let elsewhere = Uid(UID + 1);

        for _ in 0..2 {
            let mut mail = templated(84, &[]);
            let attached = attach_checked_reward(&mut world, &data, elsewhere, &mut mail);
            assert_eq!(attached, Ok(()));
        }
    }

    #[test]
    fn a_template_mail_takes_its_rows_expiry_and_star() {
        let pack = reward_pack(&[(84, 0), (STARRED_TEMPLATE, 0)], &[]);
        let mut plain = OutgoingMail {
            expire_days: None,
            ..templated(84, &[])
        };
        let mut starred = OutgoingMail {
            expire_days: None,
            ..templated(STARRED_TEMPLATE, &[])
        };

        template_expiry_and_star(&pack, &mut plain);
        template_expiry_and_star(&pack, &mut starred);

        assert_eq!(
            (plain.expire_days, plain.importance),
            (Some(3), MailImportance::Normal)
        );
        assert_eq!(
            (starred.expire_days, starred.importance),
            (Some(3), MailImportance::Starred)
        );
    }

    #[test]
    fn a_named_overflow_mail_takes_its_rows_expiry_and_star() {
        let pack = reward_pack(&[(STARRED_TEMPLATE, 0)], &[]);
        let overflow = SendOverflowMail {
            uid: Uid(UID),
            items: vec![ItemCount {
                item: ItemId(104_001),
                count: 1,
            }],
            reason: ActionReasonType::GM,
            item_limit: ItemLimitType::NONE,
            mail_config_id: STARRED_TEMPLATE,
        };

        let mails = overflow_outgoing(&pack, &MailSettings::default(), &overflow);

        let shape: Vec<_> = mails
            .iter()
            .map(|mail| (mail.expire_days, mail.importance))
            .collect();
        assert_eq!(shape, [(Some(3), MailImportance::Starred)]);
    }

    #[test]
    fn a_named_expiry_or_an_unknown_template_keeps_what_was_sent() {
        let pack = reward_pack(&[(84, 0)], &[]);
        let mut named = templated(84, &[]);
        let mut unknown = OutgoingMail {
            expire_days: None,
            ..templated(2, &[])
        };
        let mut text = OutgoingMail {
            expire_days: None,
            ..outgoing(&[])
        };

        template_expiry_and_star(&pack, &mut named);
        template_expiry_and_star(&pack, &mut unknown);
        template_expiry_and_star(&pack, &mut text);

        assert_eq!(named.expire_days, Some(7));
        assert_eq!(unknown.expire_days, None);
        assert_eq!(text.expire_days, None);
    }
}
