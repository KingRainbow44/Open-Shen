//! The item rename's moderation callout and the two rename offline ops.

use open_shen_ecs::prelude::{Entity, World};
use open_shen_player_core::avatar::rename_audit::{self, ResetReason};
use open_shen_transport::proto::{OfflineOp, ResetAvatarRenameReason, offline_op};
use open_shen_types::{AccountId, AvatarId, Uid, UnixMillis};
use reqwest::Client;
use serde::Serialize;
use tracing::debug;

use super::audit::{AuditCallout, post};
use crate::save::offline::OfflineOpRejected;

/// Official `AVATAR_RENAME_AUDIT_SOURCE_ITEM`, the only source that parks a rename here.
const SOURCE_ITEM: u32 = 1;

/// One parked item rename, as official `asyncAvatarRenameAuditRequest` posts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RenameAuditRequest {
    pub uid: Uid,
    pub account: AccountId,
    pub region: String,
    pub rename_id: u32,
    pub avatar: AvatarId,
    pub name: String,
    pub auto_fail_at: Option<UnixMillis>,
}

/// Official `AvatarRenameAuditData`, printed with its proto field names.
#[derive(Debug, Serialize)]
struct RenameAuditBody<'a> {
    aid: String,
    entity_id: String,
    lang: &'a str,
    region: &'a str,
    uid: u32,
    queue_key: &'a str,
    audit_field_list: [AuditField<'a>; 1],
    aux_field_list: Vec<AuxField>,
}

#[derive(Debug, Serialize)]
struct AuditField<'a> {
    name: &'static str,
    segment_list: [Segment<'a>; 1],
}

#[derive(Debug, Serialize)]
struct Segment<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    content: &'a str,
    /// Unix seconds; 0 without the auto fail const.
    auto_fail_time: u32,
}

#[derive(Debug, Serialize)]
struct AuxField {
    name: &'static str,
    value: String,
}

fn body<'a>(callout: &'a AuditCallout, request: &'a RenameAuditRequest) -> RenameAuditBody<'a> {
    let uid = request.uid.0.to_string();
    let aid = request.account.0.to_string();
    let rename_id = request.rename_id.to_string();
    let auto_fail_time = request
        .auto_fail_at
        .map_or(0, |at| u32::try_from(at.as_secs()).unwrap_or(u32::MAX));
    let name = AuditField {
        name: "name",
        segment_list: [Segment {
            kind: "text",
            content: &request.name,
            auto_fail_time,
        }],
    };
    let aux = |name, value: &str| AuxField {
        name,
        value: value.to_owned(),
    };

    RenameAuditBody {
        entity_id: format!("{}_{uid}_{rename_id}", request.region),
        lang: &callout.language,
        region: &request.region,
        uid: request.uid.0,
        queue_key: &callout.rename_queue_key,
        audit_field_list: [name],
        aux_field_list: vec![
            aux("uid", &uid),
            aux("rename_id", &rename_id),
            aux("avatar_id", &request.avatar.0.to_string()),
            aux("source_type", &SOURCE_ITEM.to_string()),
            aux("aid", &aid),
            aux("region", &request.region),
            aux("lang", &callout.language),
        ],
        aid,
    }
}

/// Posts a parked rename; the verdict comes back as the `AvatarRenameAuditResult` offline op.
pub(crate) async fn submit(http: &Client, callout: &AuditCallout, request: &RenameAuditRequest) {
    let Some(url) = &callout.url else {
        debug!(
            "rename audit for {} with the audit off, not sent",
            request.uid
        );
        return;
    };
    let body = body(callout, request);
    let _ = post(http, url, callout.timeout, "ItemRename", request.uid, &body).await;
}

/// The `AvatarRenameAuditResult` offline op; a verdict for a rename no longer waiting is ignored.
pub(crate) fn on_rename_audit_result(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::AvatarRenameAuditResult(verdict)) = &op.op else {
        return Err(OfflineOpRejected("not a rename audit result".to_owned()));
    };
    let (rename_id, pass) = (verdict.rename_id, verdict.pass);
    let Some(outcome) =
        rename_audit::on_audit_result(world, player, rename_id, &verdict.name, pass)
    else {
        return Err(OfflineOpRejected(format!("rename {rename_id} is unknown")));
    };

    debug!("rename {rename_id} verdict pass={pass} for {player}: {outcome:?}");
    Ok(())
}

/// The `ResetAvatarRename` offline op; an avatar with no name set is applied as ignored.
pub(crate) fn on_reset_avatar_rename(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::ResetAvatarRename(reset)) = &op.op else {
        return Err(OfflineOpRejected("not a rename reset".to_owned()));
    };
    let Some(reason) = reset_reason(reset.reason) else {
        let reason = format!("rename reset reason {} is unknown", reset.reason.0);
        return Err(OfflineOpRejected(reason));
    };

    rename_audit::reset(world, player, AvatarId(reset.avatar_id), reason);
    Ok(())
}

fn reset_reason(reason: ResetAvatarRenameReason) -> Option<ResetReason> {
    match reason {
        ResetAvatarRenameReason::NONE => Some(ResetReason::None),
        ResetAvatarRenameReason::IP_BLACK_LIST => Some(ResetReason::IpBlackList),
        ResetAvatarRenameReason::QUEST_AUDIT => Some(ResetReason::QuestAudit),
        ResetAvatarRenameReason::ACTIVE => Some(ResetReason::Active),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn request() -> RenameAuditRequest {
        RenameAuditRequest {
            uid: Uid(10001),
            account: AccountId(7),
            region: "dev".to_owned(),
            rename_id: 1,
            avatar: AvatarId(10_000_075),
            name: "Scara".to_owned(),
            auto_fail_at: Some(UnixMillis(1_795_003_200_000)),
        }
    }

    fn callout() -> AuditCallout {
        AuditCallout {
            url: Some("http://audit".into()),
            timeout: Duration::from_secs(5),
            language: "en".into(),
            rename_queue_key: "item_rename".into(),
        }
    }

    #[test]
    fn the_rename_body_carries_every_audit_data_field() {
        let callout = callout();
        let request = request();

        let json = serde_json::to_value(body(&callout, &request)).unwrap();

        let expected = serde_json::json!({
            "aid": "7",
            "entity_id": "dev_10001_1",
            "lang": "en",
            "region": "dev",
            "uid": 10001,
            "queue_key": "item_rename",
            "audit_field_list": [
                { "name": "name", "segment_list": [
                    { "type": "text", "content": "Scara", "auto_fail_time": 1_795_003_200u32 }
                ] }
            ],
            "aux_field_list": [
                { "name": "uid", "value": "10001" },
                { "name": "rename_id", "value": "1" },
                { "name": "avatar_id", "value": "10000075" },
                { "name": "source_type", "value": "1" },
                { "name": "aid", "value": "7" },
                { "name": "region", "value": "dev" },
                { "name": "lang", "value": "en" }
            ]
        });
        assert_eq!(json, expected);
    }

    #[test]
    fn a_rename_without_the_auto_fail_const_posts_auto_fail_time_0() {
        let callout = callout();
        let mut request = request();
        request.auto_fail_at = None;

        let json = serde_json::to_value(body(&callout, &request)).unwrap();

        let segment = &json["audit_field_list"][0]["segment_list"][0];
        assert_eq!(segment["auto_fail_time"], 0);
    }

    #[test]
    fn each_reset_reason_maps_to_official_and_an_unknown_one_is_refused() {
        let reasons = [
            (ResetAvatarRenameReason::NONE, ResetReason::None),
            (
                ResetAvatarRenameReason::IP_BLACK_LIST,
                ResetReason::IpBlackList,
            ),
            (
                ResetAvatarRenameReason::QUEST_AUDIT,
                ResetReason::QuestAudit,
            ),
            (ResetAvatarRenameReason::ACTIVE, ResetReason::Active),
        ];
        for (wire, reason) in reasons {
            assert_eq!(reset_reason(wire), Some(reason));
        }
        assert_eq!(reset_reason(ResetAvatarRenameReason(9)), None);
    }
}
