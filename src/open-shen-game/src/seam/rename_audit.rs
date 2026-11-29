//! The item rename's moderation callout and the two rename offline ops.

use open_shen_ecs::prelude::{Entity, World};
use open_shen_player_core::avatar::rename_audit::{self, ResetOutcome, ResetReason};
use open_shen_player_core::basic::audit::AuditOutcome;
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
    pub auto_fail_at: UnixMillis,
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
    #[serde(rename = "auto_fail_time")]
    auto_fail_secs: u32,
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
    let auto_fail_secs = u32::try_from(request.auto_fail_at.as_secs()).unwrap_or(u32::MAX);
    let name = AuditField {
        name: "name",
        segment_list: [Segment {
            kind: "text",
            content: &request.name,
            auto_fail_secs,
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

/// The `AvatarRenameAuditResult` offline op; a verdict that changed nothing parks with why.
pub(crate) fn on_rename_audit_result(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::AvatarRenameAuditResult(verdict)) = &op.op else {
        return Err(OfflineOpRejected("not a rename audit result".to_owned()));
    };
    let (rename_id, name, pass) = (verdict.rename_id, &verdict.name, verdict.pass);

    let outcome = rename_audit::on_audit_result(world, player, rename_id, name, pass);
    debug!("rename {rename_id} verdict pass={pass} for {player}: {outcome:?}");
    verdict_applied(rename_id, name, outcome)
}

/// The `ResetAvatarRename` offline op; a reset that cleared nothing parks with why.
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
    let avatar = AvatarId(reset.avatar_id);

    let outcome = rename_audit::reset(world, player, avatar, reason);
    reset_applied(avatar, outcome)
}

fn verdict_applied(
    rename_id: u32,
    name: &str,
    outcome: Option<AuditOutcome>,
) -> Result<(), OfflineOpRejected> {
    let reason = match outcome {
        Some(AuditOutcome::Applied | AuditOutcome::Rejected) => return Ok(()),
        Some(AuditOutcome::NotWaiting) => format!("rename {rename_id} has no rename waiting"),
        Some(AuditOutcome::Mismatch) => {
            format!("rename {rename_id} has another name waiting than {name:?}")
        }
        None => format!("rename {rename_id} is unknown"),
    };
    Err(OfflineOpRejected(reason))
}

fn reset_applied(avatar: AvatarId, outcome: ResetOutcome) -> Result<(), OfflineOpRejected> {
    let reason = match outcome {
        ResetOutcome::Cleared => return Ok(()),
        ResetOutcome::NoName => format!("avatar {} has no name set", avatar.0),
        ResetOutcome::UnknownAvatar => format!("avatar {} has no rename row", avatar.0),
    };
    Err(OfflineOpRejected(reason))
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
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::prelude::{GameData, Outbox, PlayerIndex, spawn_player};
    use open_shen_player_core::avatar::rename::rename_by_quest;
    use open_shen_resources::{AvatarRenameRow, AvatarTables, Table};
    use open_shen_transport::proto::{AvatarRenameAuditResult, ResetAvatarRename};
    use open_shen_types::ItemId;

    use super::*;
    use crate::runtime::testing::test_pack;

    fn request() -> RenameAuditRequest {
        RenameAuditRequest {
            uid: Uid(10001),
            account: AccountId(7),
            region: "dev".to_owned(),
            rename_id: 1,
            avatar: AvatarId(10_000_075),
            name: "Scara".to_owned(),
            auto_fail_at: UnixMillis(1_795_003_200_000),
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

    #[test]
    fn only_a_verdict_that_settled_the_audit_counts_as_applied() {
        let settled = [AuditOutcome::Applied, AuditOutcome::Rejected];
        for outcome in settled {
            assert!(verdict_applied(1, "Scara", Some(outcome)).is_ok());
        }

        let parked = [
            (Some(AuditOutcome::NotWaiting), "no rename waiting"),
            (Some(AuditOutcome::Mismatch), "another name waiting"),
            (None, "is unknown"),
        ];
        for (outcome, reason) in parked {
            let rejected = verdict_applied(1, "Scara", outcome).unwrap_err().0;
            assert!(rejected.contains(reason), "{rejected}");
        }
    }

    #[test]
    fn only_a_reset_that_cleared_a_name_counts_as_applied() {
        let avatar = AvatarId(10_000_075);

        assert!(reset_applied(avatar, ResetOutcome::Cleared).is_ok());
        let unset = reset_applied(avatar, ResetOutcome::NoName).unwrap_err().0;
        let unknown = reset_applied(avatar, ResetOutcome::UnknownAvatar)
            .unwrap_err()
            .0;

        assert!(unset.contains("no name set"), "{unset}");
        assert!(unknown.contains("no rename row"), "{unknown}");
    }

    fn rename_world() -> (World, Entity) {
        let row = AvatarRenameRow {
            id: 1,
            related_avatar_id: AvatarId(10_000_075),
            rename_item_id: ItemId(1301),
            ..AvatarRenameRow::default()
        };
        let mut pack = test_pack();
        pack.set_avatar(AvatarTables {
            renames: Table::from_rows("renames", vec![row]).unwrap(),
            ..AvatarTables::default()
        });
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<Outbox>();
        world.insert_resource(GameData(Arc::new(pack)));
        let player = spawn_player(&mut world, Uid(10001)).unwrap();
        (world, player)
    }

    fn op(op: offline_op::Op) -> OfflineOp {
        OfflineOp {
            op: Some(op),
            ..OfflineOp::default()
        }
    }

    #[test]
    fn the_rename_ops_park_an_unknown_row_or_avatar_and_apply_a_reset_that_cleared() {
        let (mut world, player) = rename_world();
        let unknown_row = op(offline_op::Op::AvatarRenameAuditResult(
            AvatarRenameAuditResult {
                rename_id: 9,
                name: "Scara".to_owned(),
                ..AvatarRenameAuditResult::default()
            },
        ));
        let reset = |avatar_id| {
            op(offline_op::Op::ResetAvatarRename(ResetAvatarRename {
                avatar_id,
                reason: ResetAvatarRenameReason::ACTIVE,
                ..ResetAvatarRename::default()
            }))
        };
        rename_by_quest(&mut world, player, AvatarId(10_000_075), "Kuni");

        let verdict = on_rename_audit_result(&mut world, player, &unknown_row);
        let unknown_avatar = on_reset_avatar_rename(&mut world, player, &reset(1));
        let cleared = on_reset_avatar_rename(&mut world, player, &reset(10_000_075));
        let again = on_reset_avatar_rename(&mut world, player, &reset(10_000_075));

        assert!(verdict.is_err() && unknown_avatar.is_err());
        assert!(cleared.is_ok());
        assert!(again.is_err());
    }
}
