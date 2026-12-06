use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::num::NonZeroU32;
use std::time::Duration;

use open_shen_common::proto::{MailAttachment, MailBody, MailImportance, MailText, mail_body};
use open_shen_common::{MAIL_CONTENT_MAX_BYTES, MAIL_SENDER_MAX_BYTES, MAIL_TITLE_MAX_BYTES};
use open_shen_data::OfflineOpRequestId;
use open_shen_types::{ItemId, ItemLimitType, UnixMillis};
use tracing::warn;

use super::global::{GlobalMail, GlobalMailId, Window};

/// Agent cap: official `addRedisMailByGame` checks none.
const MAX_GAME_ITEMS: usize = 50;
/// Official `addRedisMailByMuip`, so admin and global mails.
const MAX_ADMIN_ITEMS: usize = 20;
/// Under `BlobStore`'s 1 MiB by enough for a later read and claim mark on every mail.
const MAX_MAILBOX_BYTES: usize = 960 * 1024;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The `ActionReasonType` code a mail's claim grants under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct GrantReason(pub(crate) u32);

impl GrantReason {
    /// Official `takeMailAttachment`'s reason for a mail sent with none.
    pub(crate) const MAIL_ATTACHMENT: Self = Self(12);

    /// A body's `reason_type`; none, or one past `i32` the game would park, is `MAIL_ATTACHMENT`.
    pub(crate) fn of_body(reason_type: u32) -> Self {
        if reason_type == 0 {
            return Self::MAIL_ATTACHMENT;
        }
        if i32::try_from(reason_type).is_err() {
            warn!("mail reason {reason_type} is out of range; its claim grants as an attachment");
            return Self::MAIL_ATTACHMENT;
        }

        Self(reason_type)
    }
}

/// Per mailbox, increasing, never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct MailId(pub(crate) NonZeroU32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailItem {
    pub(crate) item_id: ItemId,
    pub(crate) count: u32,
    pub(crate) level: u32,
    pub(crate) promote_level: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Importance {
    Normal,
    Starred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadState {
    Unread,
    Read,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attachment {
    None,
    Unclaimed,
    /// Until dbgate confirmed the append of the offline op with this request id.
    Claiming(OfflineOpRequestId),
    Claimed,
}

/// The client's `MailCollectState`; nothing makes a mail collectible yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CollectState {
    NotCollectible,
    Uncollected,
    Collected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MailSource {
    Game,
    Admin,
    Global(GlobalMailId),
}

impl MailSource {
    fn max_items(self) -> usize {
        match self {
            Self::Admin => MAX_ADMIN_ITEMS,
            // `send_global` checks the admin cap; a global stored before it had 50 still loads.
            Self::Game | Self::Global(_) => MAX_GAME_ITEMS,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mail {
    pub(crate) id: MailId,
    pub(crate) content: Option<mail_body::Content>,
    pub(crate) items: Vec<MailItem>,
    pub(crate) sent_at: UnixMillis,
    pub(crate) expire_at: UnixMillis,
    pub(crate) importance: Importance,
    pub(crate) read: ReadState,
    pub(crate) attachment: Attachment,
    pub(crate) collect: CollectState,
    pub(crate) source: MailSource,
    pub(crate) item_limit: ItemLimitType,
    pub(crate) reason: GrantReason,
}

/// A mail before a mailbox gives it an id and a send time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NewMail {
    pub(crate) content: Option<mail_body::Content>,
    pub(crate) items: Vec<MailItem>,
    pub(crate) lifetime: Duration,
    pub(crate) importance: Importance,
    pub(crate) source: MailSource,
    pub(crate) item_limit: ItemLimitType,
    pub(crate) reason: GrantReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MailCaps {
    pub(crate) normal: usize,
}

#[cfg(test)]
impl MailCaps {
    /// The 7.2 `CONST_VALUE_MAIL_MAX_NUM`; collected mails would count against their own 1000.
    pub(crate) const OFFICIAL: Self = Self { normal: 1000 };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MailUpdate {
    MarkRead,
    Star,
    Unstar,
    Delete,
}

/// Mails of one item limit type and reason moved to `Claiming` under one request id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Claim {
    pub(crate) claimed: Vec<MailId>,
    /// Merged by item id.
    pub(crate) items: Vec<MailItem>,
    pub(crate) item_limit: ItemLimitType,
    pub(crate) reason: GrantReason,
    pub(crate) request: OfflineOpRequestId,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum MailError {
    #[error("mailbox is full")]
    Full,
    #[error("mail carries {0} attachments, over its sender's cap")]
    TooManyItems(usize),
    #[error("mail title is {0} bytes, over 300")]
    TitleTooLong(usize),
    #[error("mail content is {0} bytes, over 3000")]
    ContentTooLong(usize),
    #[error("mail sender is {0} bytes, over 60")]
    SenderTooLong(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Mailbox {
    pub(super) last_id: u32,
    /// Every global mail id at or below it is settled: delivered, filtered out or closed.
    pub(super) global_cursor: u32,
    pub(super) globals_above_cursor: BTreeSet<u32>,
    /// Highest offline `SendMail` op seq inserted.
    pub(super) applied_op_seq: u64,
    pub(super) mails: BTreeMap<MailId, Mail>,
}

impl NewMail {
    /// `expire_days` 0 lives `default_days`; the game fills in a template's `expireDays` first.
    pub(crate) fn from_body(
        body: MailBody,
        source: MailSource,
        default_days: u32,
    ) -> Result<Self, MailError> {
        if body.items.len() > source.max_items() {
            return Err(MailError::TooManyItems(body.items.len()));
        }
        if let Some(mail_body::Content::Text(text)) = &body.content {
            check_text(text)?;
        }

        let days = match body.expire_days {
            0 => default_days,
            days => days,
        };
        let importance = if body.importance == MailImportance::STARRED {
            Importance::Starred
        } else {
            Importance::Normal
        };

        Ok(Self {
            content: body.content,
            items: body.items.into_iter().map(MailItem::from).collect(),
            lifetime: DAY * days,
            importance,
            source,
            item_limit: ItemLimitType(body.item_limit_type),
            reason: GrantReason::of_body(body.reason_type),
        })
    }
}

fn check_text(text: &MailText) -> Result<(), MailError> {
    if text.title.len() > MAIL_TITLE_MAX_BYTES {
        return Err(MailError::TitleTooLong(text.title.len()));
    }
    if text.content.len() > MAIL_CONTENT_MAX_BYTES {
        return Err(MailError::ContentTooLong(text.content.len()));
    }
    if text.sender.len() > MAIL_SENDER_MAX_BYTES {
        return Err(MailError::SenderTooLong(text.sender.len()));
    }

    Ok(())
}

impl From<MailAttachment> for MailItem {
    fn from(attachment: MailAttachment) -> Self {
        let item = attachment.item.unwrap_or_default();
        Self {
            item_id: ItemId(item.item),
            count: item.count,
            level: attachment.level,
            promote_level: attachment.promote_level,
        }
    }
}

impl Mailbox {
    pub(crate) fn mail(&self, id: MailId) -> Option<&Mail> {
        self.mails.get(&id)
    }

    pub(crate) fn mails(&self) -> impl Iterator<Item = &Mail> {
        self.mails.values()
    }

    pub(crate) fn is_claiming(&self) -> bool {
        self.mails()
            .any(|mail| matches!(mail.attachment, Attachment::Claiming(_)))
    }

    /// Drops expired mails, unclaimed items and all; a `Claiming` mail waits until it settles.
    pub(crate) fn expire(&mut self, now: UnixMillis) -> Vec<MailId> {
        let mut expired = Vec::new();
        self.mails.retain(|&id, mail| {
            let claiming = matches!(mail.attachment, Attachment::Claiming(_));
            if claiming || mail.expire_at > now {
                return true;
            }
            expired.push(id);
            false
        });

        expired
    }

    /// Copies open global mails that admit `created`; one not open yet stays pending.
    pub(crate) fn deliver_global(
        &mut self,
        globals: &[GlobalMail],
        created: UnixMillis,
        now: UnixMillis,
        caps: MailCaps,
    ) -> Vec<MailId> {
        let mut delivered = Vec::new();
        let mut first_pending = None;
        let mut highest = self.global_cursor;
        for global in globals {
            let id = global.id.0.get();
            highest = highest.max(id);
            if id <= self.global_cursor || self.globals_above_cursor.contains(&id) {
                continue;
            }

            let settled = match global.window(now) {
                _ if global.revoked || !global.admits(created) => true,
                Window::Closed => true,
                Window::NotYet => false,
                Window::Open => match self.insert(global.copy_at(now), now, caps) {
                    Ok(mail) => {
                        delivered.push(mail);
                        true
                    }
                    Err(_) => false,
                },
            };
            if settled {
                self.globals_above_cursor.insert(id);
            } else {
                first_pending = first_pending.or(Some(id));
            }
        }

        let cursor = first_pending.map_or(highest, |pending| pending - 1);
        self.global_cursor = self.global_cursor.max(cursor);
        let cursor = self.global_cursor;
        self.globals_above_cursor.retain(|&id| id > cursor);

        delivered
    }

    /// Drops every copy of a revoked global mail, read or claimed, but one being claimed.
    pub(crate) fn drop_revoked(&mut self, globals: &[GlobalMail]) -> Vec<MailId> {
        let revoked: BTreeSet<GlobalMailId> = globals
            .iter()
            .filter(|global| global.revoked)
            .map(|global| global.id)
            .collect();

        let mut dropped = Vec::new();
        self.mails.retain(|&id, mail| {
            let MailSource::Global(global) = mail.source else {
                return true;
            };
            let claiming = matches!(mail.attachment, Attachment::Claiming(_));
            if claiming || !revoked.contains(&global) {
                return true;
            }
            dropped.push(id);
            false
        });

        dropped
    }

    /// At the cap or the byte budget it first drops mails to make room; `Full` drops none.
    pub(crate) fn insert(
        &mut self,
        mail: NewMail,
        now: UnixMillis,
        caps: MailCaps,
    ) -> Result<MailId, MailError> {
        let next = self.last_id.checked_add(1).and_then(NonZeroU32::new);
        let id = MailId(next.ok_or(MailError::Full)?);
        let attachment = if mail.items.is_empty() {
            Attachment::None
        } else {
            Attachment::Unclaimed
        };
        let stored = Mail {
            id,
            content: mail.content,
            items: mail.items,
            sent_at: now,
            expire_at: now.saturating_add(mail.lifetime),
            importance: mail.importance,
            read: ReadState::Unread,
            attachment,
            collect: CollectState::NotCollectible,
            source: mail.source,
            item_limit: mail.item_limit,
            reason: mail.reason,
        };

        let counted = self
            .mails()
            .filter(|mail| mail.collect != CollectState::Collected)
            .count();
        let bytes = self.stored_len() + stored.stored_len();
        for removed in self.room_for(counted, bytes, caps)? {
            self.mails.remove(&removed);
        }

        self.mails.insert(id, stored);
        self.last_id = id.0.get();

        Ok(id)
    }

    /// Soonest expiry first, as official `ensureSpaceForNewMail`: all picked before any goes.
    fn room_for(
        &self,
        mut counted: usize,
        mut bytes: usize,
        caps: MailCaps,
    ) -> Result<Vec<MailId>, MailError> {
        let mut removable: Vec<&Mail> = self
            .mails()
            .filter(|mail| matches!(mail.attachment, Attachment::None | Attachment::Claimed))
            .filter(|mail| mail.collect != CollectState::Collected)
            .collect();
        removable.sort_by_key(|mail| (mail.expire_at, mail.id));

        let mut removable = removable.into_iter();
        let mut picked = Vec::new();
        while counted >= caps.normal || bytes > MAX_MAILBOX_BYTES {
            let mail = removable.next().ok_or(MailError::Full)?;
            counted -= 1;
            bytes -= mail.stored_len();
            picked.push(mail.id);
        }

        Ok(picked)
    }

    /// Inserts once per `seq`; a seq at or below the last applied one is `Ok(None)`.
    pub(crate) fn insert_from_op(
        &mut self,
        seq: u64,
        mail: NewMail,
        now: UnixMillis,
        caps: MailCaps,
    ) -> Result<Option<MailId>, MailError> {
        if seq <= self.applied_op_seq {
            return Ok(None);
        }

        let id = self.insert(mail, now, caps)?;
        self.applied_op_seq = seq;

        Ok(Some(id))
    }

    /// The ids changed; `Delete` skips a mail being claimed, so a refused append can put it back.
    pub(crate) fn update(&mut self, op: MailUpdate, ids: &[MailId]) -> Vec<MailId> {
        let mut changed = Vec::new();
        for &id in ids {
            let Some(mail) = self.mails.get_mut(&id) else {
                continue;
            };
            if apply_update(op, mail) {
                changed.push(id);
            }
        }

        if op == MailUpdate::Delete {
            for id in &changed {
                self.mails.remove(id);
            }
        }

        changed
    }

    /// `[multi.mail] strict_delete`'s filter, stricter than official: no unclaimed or starred mail.
    pub(crate) fn strictly_deletable(&self, ids: &[MailId]) -> Vec<MailId> {
        let deletable = |mail: &Mail| {
            mail.attachment != Attachment::Unclaimed && mail.importance != Importance::Starred
        };
        let kept = ids
            .iter()
            .filter(|id| self.mails.get(*id).is_some_and(deletable));
        kept.copied().collect()
    }

    /// Marks the unclaimed, unexpired mails among `ids` `Claiming`, one claim per type and reason.
    pub(crate) fn claim(
        &mut self,
        ids: &[MailId],
        now: UnixMillis,
        mut next_request: impl FnMut() -> OfflineOpRequestId,
    ) -> Vec<Claim> {
        let mut claims: BTreeMap<(ItemLimitType, GrantReason), Claim> = BTreeMap::new();
        for &id in ids {
            let Some(mail) = self.mails.get_mut(&id) else {
                continue;
            };
            if mail.attachment != Attachment::Unclaimed || mail.expire_at <= now {
                continue;
            }

            let key = (mail.item_limit, mail.reason);
            let claim = claims.entry(key).or_insert_with(|| Claim {
                claimed: Vec::new(),
                items: Vec::new(),
                item_limit: mail.item_limit,
                reason: mail.reason,
                request: next_request(),
            });
            mail.attachment = Attachment::Claiming(claim.request);
            claim.claimed.push(id);
            merge_items(&mut claim.items, &mail.items);
        }

        claims.into_values().collect()
    }

    /// Every claim still waiting on its append, one per request id.
    pub(crate) fn pending_claims(&self) -> Vec<Claim> {
        let mut claims: Vec<Claim> = Vec::new();
        for mail in self.mails() {
            let Attachment::Claiming(request) = mail.attachment else {
                continue;
            };
            let index = match claims.iter().position(|claim| claim.request == request) {
                Some(index) => index,
                None => {
                    claims.push(Claim {
                        claimed: Vec::new(),
                        items: Vec::new(),
                        item_limit: mail.item_limit,
                        reason: mail.reason,
                        request,
                    });
                    claims.len() - 1
                }
            };
            claims[index].claimed.push(mail.id);
            merge_items(&mut claims[index].items, &mail.items);
        }

        claims
    }

    /// `Claiming(request)` to `Claimed` once appended; read unless starred, as official.
    pub(crate) fn confirm(&mut self, request: OfflineOpRequestId) -> Vec<MailId> {
        let confirmed = self.settle(request, Attachment::Claimed);
        for id in &confirmed {
            let mail = self.mails.get_mut(id).expect("settle returns stored ids");
            if mail.importance == Importance::Normal {
                mail.read = ReadState::Read;
            }
        }

        confirmed
    }

    /// `Claiming(request)` back to `Unclaimed`, after a definite refusal.
    pub(crate) fn unclaim(&mut self, request: OfflineOpRequestId) -> Vec<MailId> {
        self.settle(request, Attachment::Unclaimed)
    }

    fn settle(&mut self, request: OfflineOpRequestId, settled: Attachment) -> Vec<MailId> {
        let mut changed = Vec::new();
        for mail in self.mails.values_mut() {
            if mail.attachment == Attachment::Claiming(request) {
                mail.attachment = settled;
                changed.push(mail.id);
            }
        }

        changed
    }
}

/// Whether `op` changed the mail; for `Delete`, whether it may go.
fn apply_update(op: MailUpdate, mail: &mut Mail) -> bool {
    match op {
        MailUpdate::MarkRead => mem::replace(&mut mail.read, ReadState::Read) == ReadState::Unread,
        MailUpdate::Star => {
            mem::replace(&mut mail.importance, Importance::Starred) == Importance::Normal
        }
        MailUpdate::Unstar => {
            mem::replace(&mut mail.importance, Importance::Normal) == Importance::Starred
        }
        MailUpdate::Delete => !matches!(mail.attachment, Attachment::Claiming(_)),
    }
}

fn merge_items(merged: &mut Vec<MailItem>, items: &[MailItem]) {
    for item in items {
        match merged.iter_mut().find(|kept| kept.item_id == item.item_id) {
            Some(kept) => kept.count = kept.count.saturating_add(item.count),
            None => merged.push(item.clone()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::num::NonZeroU64;

    use open_shen_common::proto::{ItemCount, MailAttachment};
    use open_shen_proto::game::ActionReasonType;

    use super::*;

    pub(crate) const NOW: UnixMillis = UnixMillis(1_800_000_000_000);

    pub(crate) fn id(value: u32) -> MailId {
        MailId(NonZeroU32::new(value).unwrap())
    }

    pub(crate) fn request(value: u64) -> OfflineOpRequestId {
        OfflineOpRequestId(NonZeroU64::new(value).unwrap())
    }

    pub(crate) fn item(item_id: u32, count: u32) -> MailItem {
        MailItem {
            item_id: ItemId(item_id),
            count,
            level: 0,
            promote_level: 0,
        }
    }

    pub(crate) fn new_mail(items: Vec<MailItem>) -> NewMail {
        NewMail {
            content: None,
            items,
            lifetime: DAY,
            importance: Importance::Normal,
            source: MailSource::Game,
            item_limit: ItemLimitType::NONE,
            reason: GrantReason::MAIL_ATTACHMENT,
        }
    }

    fn caps(normal: usize) -> MailCaps {
        MailCaps { normal }
    }

    fn ids(mailbox: &Mailbox) -> Vec<u32> {
        mailbox.mails().map(|mail| mail.id.0.get()).collect()
    }

    fn mailbox_of(mails: &[Vec<MailItem>]) -> Mailbox {
        let mut mailbox = Mailbox::default();
        for items in mails {
            mailbox
                .insert(new_mail(items.clone()), NOW, caps(100))
                .unwrap();
        }
        mailbox
    }

    #[test]
    fn a_body_s_reason_grants_its_claim_and_none_or_one_past_i32_grants_as_an_attachment() {
        let reason = |reason_type| {
            let body = MailBody {
                reason_type,
                ..MailBody::default()
            };
            NewMail::from_body(body, MailSource::Game, 30)
                .unwrap()
                .reason
        };

        assert_eq!(reason(55), GrantReason(55));
        assert_eq!(reason(0), GrantReason::MAIL_ATTACHMENT);
        assert_eq!(reason(u32::MAX), GrantReason::MAIL_ATTACHMENT);
    }

    #[test]
    fn mail_attachment_is_the_client_s_mail_attachment_reason() {
        let client = ActionReasonType::MAIL_ATTACHMENT.0;

        assert_eq!(i32::try_from(GrantReason::MAIL_ATTACHMENT.0), Ok(client));
    }

    #[test]
    fn a_body_takes_its_expire_days_or_the_default() {
        let attachment = MailAttachment {
            item: Some(ItemCount {
                item: 201,
                count: 5,
                ..ItemCount::default()
            }),
            level: 2,
            ..MailAttachment::default()
        };
        let text = MailText {
            title: "t".into(),
            ..MailText::default()
        };
        let body = MailBody {
            content: Some(mail_body::Content::Text(text)),
            items: vec![attachment.clone()],
            expire_days: 7,
            ..MailBody::default()
        };
        let mail = NewMail::from_body(body.clone(), MailSource::Admin, 30).unwrap();
        assert_eq!(mail.lifetime, DAY * 7);
        assert_eq!(
            mail.items,
            [MailItem {
                level: 2,
                ..item(201, 5)
            }]
        );
        assert_eq!(mail.importance, Importance::Normal);

        let defaulted = MailBody {
            expire_days: 0,
            ..body.clone()
        };
        let mail = NewMail::from_body(defaulted, MailSource::Admin, 30).unwrap();
        assert_eq!(mail.lifetime, DAY * 30);
    }

    #[test]
    fn an_admin_mail_carries_at_most_20_items_and_a_game_or_stored_global_mail_50() {
        let attachment = MailAttachment {
            item: Some(ItemCount {
                item: 201,
                count: 1,
                ..ItemCount::default()
            }),
            ..MailAttachment::default()
        };
        let carrying = |count| MailBody {
            items: vec![attachment.clone(); count],
            ..MailBody::default()
        };
        let global = MailSource::Global(GlobalMailId(NonZeroU32::new(1).unwrap()));
        let parse = |count, source| NewMail::from_body(carrying(count), source, 30).map(|_| ());

        assert_eq!(parse(20, MailSource::Admin), Ok(()));
        let refused = parse(21, MailSource::Admin);
        assert_eq!(refused, Err(MailError::TooManyItems(21)));
        for source in [MailSource::Game, global] {
            assert_eq!(parse(50, source), Ok(()));
            assert_eq!(parse(51, source), Err(MailError::TooManyItems(51)));
        }
    }

    #[test]
    fn a_text_over_the_official_byte_limits_is_refused() {
        let text = |title: usize, content: usize, sender: usize| MailBody {
            content: Some(mail_body::Content::Text(MailText {
                title: "t".repeat(title),
                content: "c".repeat(content),
                sender: "s".repeat(sender),
                ..MailText::default()
            })),
            ..MailBody::default()
        };
        let parse = |body| NewMail::from_body(body, MailSource::Admin, 30).map(|_| ());

        assert_eq!(parse(text(300, 3000, 60)), Ok(()));
        assert_eq!(parse(text(301, 0, 0)), Err(MailError::TitleTooLong(301)));
        assert_eq!(
            parse(text(0, 3001, 0)),
            Err(MailError::ContentTooLong(3001))
        );
        assert_eq!(parse(text(0, 0, 61)), Err(MailError::SenderTooLong(61)));
    }

    #[test]
    fn a_mail_past_the_byte_budget_makes_room_or_is_full() {
        let bulky = |items| NewMail {
            content: Some(mail_body::Content::Text(MailText {
                content: "x".repeat(300 * 1024),
                ..MailText::default()
            })),
            ..new_mail(items)
        };
        let mut mailbox = Mailbox::default();
        for item_id in 201..204 {
            mailbox
                .insert(bulky(vec![item(item_id, 1)]), NOW, caps(10))
                .unwrap();
        }

        let refused = mailbox.insert(bulky(vec![]), NOW, caps(10));
        assert_eq!(refused, Err(MailError::Full));
        mailbox.claim(&[id(1)], NOW, || request(1));
        mailbox.confirm(request(1));
        mailbox.insert(bulky(vec![]), NOW, caps(10)).unwrap();
        assert_eq!(ids(&mailbox), [2, 3, 4]);
    }

    #[test]
    fn mailbox_ids_increase_and_are_never_reused_after_delete() {
        let mut mailbox = mailbox_of(&[vec![], vec![]]);
        assert_eq!(ids(&mailbox), [1, 2]);
        mailbox.update(MailUpdate::Delete, &[id(2)]);
        let next = mailbox.insert(new_mail(vec![]), NOW, caps(100)).unwrap();
        assert_eq!(next, id(3));
        assert_eq!(ids(&mailbox), [1, 3]);
    }

    #[test]
    fn a_new_mail_is_unread_and_expires_after_its_lifetime() {
        let mut mailbox = Mailbox::default();
        let plain = mailbox.insert(new_mail(vec![]), NOW, caps(10)).unwrap();
        let gift = mailbox
            .insert(new_mail(vec![item(201, 1)]), NOW, caps(10))
            .unwrap();
        let plain = mailbox.mail(plain).unwrap();
        assert_eq!(plain.read, ReadState::Unread);
        assert_eq!(plain.attachment, Attachment::None);
        assert_eq!(plain.collect, CollectState::NotCollectible);
        assert_eq!(
            (plain.sent_at, plain.expire_at),
            (NOW, NOW.saturating_add(DAY))
        );
        assert_eq!(
            mailbox.mail(gift).unwrap().attachment,
            Attachment::Unclaimed
        );
    }

    #[test]
    fn making_room_removes_the_soonest_expiring_mail_without_unclaimed_items() {
        let mut mailbox = Mailbox::default();
        let lifetimes = [
            (vec![item(201, 1)], 1),
            (vec![], 3),
            (vec![], 2),
            (vec![item(202, 1)], 4),
        ];
        for (items, days) in lifetimes {
            let mail = NewMail {
                lifetime: DAY * days,
                ..new_mail(items)
            };
            mailbox.insert(mail, NOW, caps(10)).unwrap();
        }
        mailbox.update(MailUpdate::Star, &[id(3)]);
        mailbox.claim(&[id(4)], NOW, || request(1));
        mailbox.confirm(request(1));

        let late = NewMail {
            lifetime: DAY * 10,
            ..new_mail(vec![])
        };
        mailbox.insert(late.clone(), NOW, caps(4)).unwrap();
        assert_eq!(ids(&mailbox), [1, 2, 4, 5]);
        mailbox.insert(late.clone(), NOW, caps(4)).unwrap();
        assert_eq!(ids(&mailbox), [1, 4, 5, 6]);
        mailbox.insert(late, NOW, caps(4)).unwrap();
        assert_eq!(ids(&mailbox), [1, 5, 6, 7]);
    }

    #[test]
    fn a_mailbox_of_unclaimed_items_at_the_cap_refuses_a_new_mail_with_full() {
        let mut mailbox = mailbox_of(&[vec![item(201, 1)], vec![item(202, 1)]]);
        mailbox.update(MailUpdate::MarkRead, &[id(1), id(2)]);
        let refused = mailbox.insert(new_mail(vec![]), NOW, caps(2));
        assert_eq!(refused, Err(MailError::Full));
        assert_eq!(ids(&mailbox), [1, 2]);
    }

    #[test]
    fn a_mailbox_that_cannot_make_enough_room_removes_nothing() {
        let mut mailbox = mailbox_of(&[vec![], vec![item(201, 1)], vec![item(202, 1)]]);
        let refused = mailbox.insert(new_mail(vec![]), NOW, caps(2));
        assert_eq!(refused, Err(MailError::Full));
        assert_eq!(ids(&mailbox), [1, 2, 3]);
    }

    #[test]
    fn a_claiming_mail_is_never_removed_to_make_room_or_by_expiry() {
        let mut mailbox = mailbox_of(&[vec![item(201, 1)]]);
        mailbox.update(MailUpdate::MarkRead, &[id(1)]);
        mailbox.claim(&[id(1)], NOW, || request(9));

        let refused = mailbox.insert(new_mail(vec![]), NOW, caps(1));
        assert_eq!(refused, Err(MailError::Full));
        assert!(mailbox.expire(NOW.saturating_add(DAY * 2)).is_empty());
        assert_eq!(ids(&mailbox), [1]);
    }

    #[test]
    fn expired_mails_are_removed_even_with_unclaimed_items() {
        let mut mailbox = mailbox_of(&[vec![item(201, 1)], vec![]]);
        let later = NewMail {
            lifetime: DAY * 3,
            ..new_mail(vec![])
        };
        mailbox.insert(later, NOW, caps(10)).unwrap();

        assert!(mailbox.expire(NOW).is_empty());
        let expired = mailbox.expire(NOW.saturating_add(DAY));
        assert_eq!(expired, [id(1), id(2)]);
        assert_eq!(ids(&mailbox), [3]);
    }

    fn starred_unclaimed_claimed_and_claiming() -> Mailbox {
        let mut mailbox = mailbox_of(&[
            vec![item(201, 1)],
            vec![],
            vec![],
            vec![item(202, 1)],
            vec![item(203, 1)],
        ]);
        mailbox.update(MailUpdate::Star, &[id(2)]);
        mailbox.claim(&[id(4)], NOW, || request(1));
        mailbox.confirm(request(1));
        mailbox.claim(&[id(5)], NOW, || request(2));
        mailbox
    }

    #[test]
    fn delete_removes_any_mail_but_one_being_claimed() {
        let mut mailbox = starred_unclaimed_claimed_and_claiming();

        let asked = [id(1), id(2), id(3), id(4), id(5), id(9)];
        let deleted = mailbox.update(MailUpdate::Delete, &asked);
        assert_eq!(deleted, [id(1), id(2), id(3), id(4)]);
        assert_eq!(ids(&mailbox), [5]);
    }

    #[test]
    fn the_strict_delete_keeps_unclaimed_and_starred_mails() {
        let mut mailbox = starred_unclaimed_claimed_and_claiming();

        let asked = [id(1), id(2), id(3), id(4), id(5), id(9)];
        let kept = mailbox.strictly_deletable(&asked);
        let deleted = mailbox.update(MailUpdate::Delete, &kept);
        assert_eq!(deleted, [id(3), id(4)]);
        assert_eq!(ids(&mailbox), [1, 2, 5]);
    }

    #[test]
    fn update_reports_only_the_mails_it_changed() {
        let mut mailbox = mailbox_of(&[vec![], vec![]]);
        assert_eq!(
            mailbox.update(MailUpdate::MarkRead, &[id(1), id(7)]),
            [id(1)]
        );
        assert!(mailbox.update(MailUpdate::MarkRead, &[id(1)]).is_empty());
        assert_eq!(
            mailbox.update(MailUpdate::Star, &[id(1), id(2)]),
            [id(1), id(2)]
        );
        assert_eq!(mailbox.update(MailUpdate::Unstar, &[id(2)]), [id(2)]);
        assert_eq!(mailbox.mail(id(1)).unwrap().importance, Importance::Starred);
        assert_eq!(mailbox.mail(id(2)).unwrap().importance, Importance::Normal);
        assert_eq!(mailbox.mail(id(1)).unwrap().read, ReadState::Read);
    }

    #[test]
    fn claim_merges_items_by_id_and_marks_only_unclaimed_unexpired_mails() {
        let mut mailbox = mailbox_of(&[
            vec![item(201, 1), item(202, 2)],
            vec![item(201, 3)],
            vec![],
            vec![item(203, 1)],
        ]);
        let short = NewMail {
            lifetime: Duration::from_secs(1),
            ..new_mail(vec![item(204, 1)])
        };
        mailbox.insert(short, NOW, caps(10)).unwrap();
        mailbox.claim(&[id(4)], NOW, || request(1));

        let later = NOW.saturating_add(Duration::from_secs(5));
        let asked = [id(1), id(2), id(3), id(4), id(5)];
        let [claim] = &mailbox.claim(&asked, later, || request(2))[..] else {
            panic!("one claim expected");
        };
        assert_eq!(claim.claimed, [id(1), id(2)]);
        assert_eq!(claim.items, [item(201, 4), item(202, 2)]);
        assert_eq!(claim.request, request(2));
        assert_eq!(
            mailbox.mail(id(4)).unwrap().attachment,
            Attachment::Claiming(request(1))
        );
        assert_eq!(
            mailbox.mail(id(5)).unwrap().attachment,
            Attachment::Unclaimed
        );
    }

    #[test]
    fn claiming_a_mail_marks_it_read_unless_starred() {
        let mut mailbox = mailbox_of(&[vec![item(201, 1)], vec![item(202, 1)], vec![item(203, 1)]]);
        mailbox.update(MailUpdate::Star, &[id(2)]);
        mailbox.claim(&[id(1), id(2)], NOW, || request(1));
        mailbox.claim(&[id(3)], NOW, || request(2));
        mailbox.confirm(request(1));
        mailbox.unclaim(request(2));

        let read = |value| mailbox.mail(id(value)).unwrap().read;
        assert_eq!(read(1), ReadState::Read);
        assert_eq!(read(2), ReadState::Unread);
        assert_eq!(read(3), ReadState::Unread);
    }

    #[test]
    fn a_claim_takes_one_request_per_item_limit_type() {
        let capped = |items| NewMail {
            item_limit: ItemLimitType::BLOSSOM_CHEST_DROP,
            ..new_mail(items)
        };
        let mut mailbox = Mailbox::default();
        for mail in [
            new_mail(vec![item(201, 1)]),
            capped(vec![item(202, 2)]),
            new_mail(vec![item(201, 3)]),
        ] {
            mailbox.insert(mail, NOW, caps(10)).unwrap();
        }
        let mut drawn = 0;
        let next_request = || {
            drawn += 1;
            request(drawn)
        };

        let claims = mailbox.claim(&[id(2), id(1), id(3)], NOW, next_request);

        let expected = [
            Claim {
                claimed: vec![id(1), id(3)],
                items: vec![item(201, 4)],
                item_limit: ItemLimitType::NONE,
                reason: GrantReason::MAIL_ATTACHMENT,
                request: request(2),
            },
            Claim {
                claimed: vec![id(2)],
                items: vec![item(202, 2)],
                item_limit: ItemLimitType::BLOSSOM_CHEST_DROP,
                reason: GrantReason::MAIL_ATTACHMENT,
                request: request(1),
            },
        ];
        assert_eq!(claims, expected);
        assert_eq!(mailbox.pending_claims(), expected);
    }

    #[test]
    fn pending_claims_are_grouped_by_request_and_settle_by_it() {
        let mut mailbox = mailbox_of(&[vec![item(201, 1)], vec![item(201, 2)], vec![item(202, 1)]]);
        mailbox.claim(&[id(1), id(2)], NOW, || request(5));
        mailbox.claim(&[id(3)], NOW, || request(4));
        assert!(mailbox.is_claiming());

        let pending = mailbox.pending_claims();
        let expected = [
            Claim {
                claimed: vec![id(1), id(2)],
                items: vec![item(201, 3)],
                item_limit: ItemLimitType::NONE,
                reason: GrantReason::MAIL_ATTACHMENT,
                request: request(5),
            },
            Claim {
                claimed: vec![id(3)],
                items: vec![item(202, 1)],
                item_limit: ItemLimitType::NONE,
                reason: GrantReason::MAIL_ATTACHMENT,
                request: request(4),
            },
        ];
        assert_eq!(pending, expected);

        assert_eq!(mailbox.confirm(request(5)), [id(1), id(2)]);
        assert_eq!(mailbox.unclaim(request(4)), [id(3)]);
        assert!(!mailbox.is_claiming());
        assert_eq!(mailbox.mail(id(1)).unwrap().attachment, Attachment::Claimed);
        assert_eq!(
            mailbox.mail(id(3)).unwrap().attachment,
            Attachment::Unclaimed
        );
    }

    #[test]
    fn an_offline_send_mail_op_is_inserted_once_per_seq() {
        let mut mailbox = Mailbox::default();
        let first = mailbox.insert_from_op(4, new_mail(vec![item(201, 1)]), NOW, caps(10));
        assert_eq!(first, Ok(Some(id(1))));
        assert_eq!(
            mailbox.insert_from_op(4, new_mail(vec![]), NOW, caps(10)),
            Ok(None)
        );
        assert_eq!(
            mailbox.insert_from_op(3, new_mail(vec![]), NOW, caps(10)),
            Ok(None)
        );
        assert_eq!(ids(&mailbox), [1]);

        let full = mailbox.insert_from_op(5, new_mail(vec![]), NOW, caps(1));
        assert_eq!(full, Err(MailError::Full));
        let retried = mailbox.insert_from_op(5, new_mail(vec![]), NOW, caps(10));
        assert_eq!(retried, Ok(Some(id(2))));
    }

    mod global {
        use super::*;
        use crate::mail::global::tests::global;

        fn delivered_sources(mailbox: &Mailbox) -> Vec<u32> {
            let mut sources = Vec::new();
            for mail in mailbox.mails() {
                if let MailSource::Global(id) = mail.source {
                    sources.push(id.0.get());
                }
            }
            sources
        }

        #[test]
        fn global_mail_is_delivered_once_and_only_inside_its_window() {
            let window = global(7, NOW, NOW.saturating_add(DAY));
            let mut mailbox = Mailbox::default();
            let created = UnixMillis(0);

            let early = UnixMillis(NOW.0 - 1);
            assert!(
                mailbox
                    .deliver_global(std::slice::from_ref(&window), created, early, caps(10))
                    .is_empty()
            );
            let delivered =
                mailbox.deliver_global(std::slice::from_ref(&window), created, NOW, caps(10));
            assert_eq!(delivered, [id(1)]);
            assert!(
                mailbox
                    .deliver_global(std::slice::from_ref(&window), created, NOW, caps(10))
                    .is_empty()
            );
            assert_eq!(delivered_sources(&mailbox), [7]);

            let mut late = Mailbox::default();
            let closed = NOW.saturating_add(DAY);
            assert!(
                late.deliver_global(&[window], created, closed, caps(10))
                    .is_empty()
            );
        }

        #[test]
        fn a_delivered_global_mail_expires_when_its_window_ends() {
            let end = NOW.saturating_add(Duration::from_secs(90));
            let window = global(4, NOW, end);
            let mut mailbox = Mailbox::default();
            let later = NOW.saturating_add(Duration::from_secs(30));
            let delivered = mailbox.deliver_global(&[window], UnixMillis(0), later, caps(10));
            assert_eq!(mailbox.mail(delivered[0]).unwrap().expire_at, end);
        }

        #[test]
        fn a_revoked_global_mail_is_settled_without_a_copy() {
            let revoked = GlobalMail {
                revoked: true,
                ..global(6, NOW, NOW.saturating_add(DAY))
            };
            let mut mailbox = Mailbox::default();
            let delivered = mailbox.deliver_global(&[revoked], UnixMillis(0), NOW, caps(10));
            assert!(delivered.is_empty());
            assert_eq!(mailbox.global_cursor, 6);
        }

        #[test]
        fn a_revoked_global_mail_drops_every_copy_but_one_being_claimed() {
            let window = global(6, NOW, NOW.saturating_add(DAY));
            let mut mailbox = mailbox_of(&[vec![], vec![item(201, 1)]]);
            for _ in 0..4 {
                mailbox.insert(window.copy_at(NOW), NOW, caps(10)).unwrap();
            }
            mailbox.update(MailUpdate::MarkRead, &[id(4)]);
            mailbox.claim(&[id(5)], NOW, || request(1));
            mailbox.confirm(request(1));
            mailbox.claim(&[id(6)], NOW, || request(2));

            let other = global(7, NOW, NOW.saturating_add(DAY));
            let revoked = GlobalMail {
                revoked: true,
                ..window
            };
            let dropped = mailbox.drop_revoked(&[revoked.clone(), other]);
            assert_eq!(dropped, [id(3), id(4), id(5)]);
            assert_eq!(ids(&mailbox), [1, 2, 6]);
            assert!(mailbox.drop_revoked(&[revoked]).is_empty());
        }

        #[test]
        fn global_mail_skips_players_created_after_its_filter() {
            let window = global(7, NOW, NOW.saturating_add(DAY));
            let created_before = window.created_before;
            let mut newcomer = Mailbox::default();
            let delivered = newcomer.deliver_global(
                std::slice::from_ref(&window),
                created_before,
                NOW,
                caps(10),
            );
            assert!(delivered.is_empty());

            let mut veteran = Mailbox::default();
            let older = UnixMillis(created_before.0 - 1);
            assert_eq!(
                veteran.deliver_global(&[window], older, NOW, caps(10)),
                [id(1)]
            );
        }

        #[test]
        fn an_older_global_mail_opening_later_is_still_delivered() {
            let later = global(5, NOW.saturating_add(DAY), NOW.saturating_add(DAY * 2));
            let open = global(9, NOW, NOW.saturating_add(DAY * 2));
            let globals = [later, open];
            let mut mailbox = Mailbox::default();

            mailbox.deliver_global(&globals, UnixMillis(0), NOW, caps(10));
            assert_eq!(delivered_sources(&mailbox), [9]);
            let opened = NOW.saturating_add(DAY);
            mailbox.deliver_global(&globals, UnixMillis(0), opened, caps(10));
            mailbox.deliver_global(&globals, UnixMillis(0), opened, caps(10));
            assert_eq!(delivered_sources(&mailbox), [9, 5]);
            assert_eq!(mailbox.global_cursor, 9);
            assert!(mailbox.globals_above_cursor.is_empty());
        }

        #[test]
        fn a_bulky_global_mail_that_cannot_fit_leaves_the_mailbox_untouched() {
            let bulky = || {
                Some(mail_body::Content::Text(MailText {
                    content: "x".repeat(300 * 1024),
                    ..MailText::default()
                }))
            };
            let mut mailbox = mailbox_of(&[vec![item(201, 1)]]);
            mailbox.claim(&[id(1)], NOW, || request(1));
            mailbox.confirm(request(1));
            for item_id in 202..205 {
                let mail = NewMail {
                    content: bulky(),
                    ..new_mail(vec![item(item_id, 1)])
                };
                mailbox.insert(mail, NOW, caps(10)).unwrap();
            }

            let window = global(3, NOW, NOW.saturating_add(DAY));
            let bulky_global = GlobalMail {
                mail: NewMail {
                    content: bulky(),
                    ..window.mail.clone()
                },
                ..window
            };
            let delivered = mailbox.deliver_global(&[bulky_global], UnixMillis(0), NOW, caps(10));
            assert!(delivered.is_empty());
            assert_eq!(ids(&mailbox), [1, 2, 3, 4]);
        }

        #[test]
        fn a_global_mail_that_finds_the_mailbox_full_waits_for_room() {
            let window = global(3, NOW, NOW.saturating_add(DAY));
            let mut mailbox = mailbox_of(&[vec![item(201, 1)]]);
            let full =
                mailbox.deliver_global(std::slice::from_ref(&window), UnixMillis(0), NOW, caps(1));
            assert!(full.is_empty());

            mailbox.claim(&[id(1)], NOW, || request(1));
            mailbox.confirm(request(1));
            let delivered = mailbox.deliver_global(&[window], UnixMillis(0), NOW, caps(1));
            assert_eq!(delivered, [id(2)]);
        }
    }
}
