//! Requests player-side crates push to the world, each executed once by the game.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ActionReasonType;
use open_shen_types::{
    AvatarId, DungeonId, Guid, ItemCount, ItemId, ItemLimitType, PointId, SceneId, Uid, UnixMillis,
    Vec3,
};

use crate::basic::profile::audit::AuditKind;

#[derive(Clone, Debug)]
pub struct TransferPlayer {
    pub uid: Uid,
    pub dest: TransferDest,
    pub reason: TransferReason,
}

/// A dungeon is never a destination here, as it is entered through `EnterDungeon`.
#[derive(Clone, Debug, PartialEq)]
pub enum TransferDest {
    Point {
        scene_id: SceneId,
        point_id: PointId,
    },
    Position {
        scene_id: SceneId,
        pos: Vec3,
        rot: Vec3,
    },
    /// A named dummy point of the scene, looked up by world-scene.
    DummyPoint { scene_id: SceneId, name: Arc<str> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferReason {
    Quest,
    Waypoint,
    Command,
    ItemUse,
    Dungeon,
}

#[derive(Clone, Debug)]
pub struct HealAvatar {
    pub avatar: Guid,
    pub amount: HealAmount,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HealAmount {
    Flat(f32),
    MaxHpRatio(f32),
}

#[derive(Clone, Debug)]
pub struct AddAvatarEnergy {
    pub avatar: Guid,
    pub amount: f32,
}

#[derive(Clone, Debug)]
pub struct ReviveAvatar {
    pub avatar: Guid,
    pub hp_ratio: f32,
}

/// `secs` is the buff's own duration, passed through to world-combat's `add_server_buff`.
#[derive(Clone, Debug)]
pub struct AddServerBuff {
    pub avatar: Guid,
    pub buff_id: u32,
    pub secs: f32,
}

#[derive(Clone, Debug)]
pub struct DelServerBuff {
    pub avatar: Guid,
    pub buff_id: u32,
}

/// Run the world side of a material used on gain, on the player's own team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseGainedItem {
    pub uid: Uid,
    pub item: ItemId,
    pub count: u32,
}

/// Save this player now, pushed after grants that must not be lost.
#[derive(Clone, Debug)]
pub struct RequestSave {
    pub uid: Uid,
}

/// Post a nickname or signature to the operator's moderation service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmitAudit {
    pub uid: Uid,
    pub kind: AuditKind,
    pub content: String,
    pub auto_pass_at: UnixMillis,
}

/// Post an item rename waiting for its verdict to the operator's moderation service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmitRenameAudit {
    pub uid: Uid,
    pub rename_id: u32,
    pub avatar: AvatarId,
    pub name: String,
    pub auto_fail_at: UnixMillis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendMail {
    pub to: Uid,
    pub mail: OutgoingMail,
}

/// `SendMail` appended under `key`, so a replay while the first append is queued mails once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendKeyedMail {
    pub to: Uid,
    pub mail: OutgoingMail,
    pub key: u64,
}

/// A whole reward the bag could not place, its template picked by the mail feature from `reason`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendOverflowMail {
    pub uid: Uid,
    pub items: Vec<ItemCount>,
    pub reason: ActionReasonType,
    /// Kept, so the claim counts the items against it.
    pub item_limit: ItemLimitType,
    /// The `MailExcelConfigData` id the caller names, 0 for none.
    pub mail_config_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingMail {
    pub content: MailContent,
    /// At most 50, as multi refuses more.
    pub items: Vec<MailAttachment>,
    /// `None`: the template's `expireDays`, else multi's default.
    pub expire_days: Option<u32>,
    pub importance: MailImportance,
    /// Both are kept for the claim, where `NONE` claims as a mail attachment.
    pub reason: ActionReasonType,
    pub item_limit: ItemLimitType,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailContent {
    /// `MailExcelConfigData` id.
    Template {
        config_id: u32,
        arguments: Vec<String>,
    },
    Text {
        title: String,
        content: String,
        sender: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MailAttachment {
    pub item: ItemId,
    pub count: u32,
    pub level: u32,
    pub promote_level: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MailImportance {
    #[default]
    Normal,
    Starred,
}

#[derive(Clone, Debug)]
pub struct EnterDungeon {
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub point_id: PointId,
}

impl Intent for TransferPlayer {}
impl Intent for HealAvatar {}
impl Intent for AddAvatarEnergy {}
impl Intent for ReviveAvatar {}
impl Intent for AddServerBuff {}
impl Intent for DelServerBuff {}
impl Intent for UseGainedItem {}
impl Intent for RequestSave {}
impl Intent for SubmitAudit {}
impl Intent for SubmitRenameAudit {}
impl Intent for SendMail {}
impl Intent for SendKeyedMail {}
impl Intent for SendOverflowMail {}
impl Intent for EnterDungeon {}
