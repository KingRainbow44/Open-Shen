use std::num::{NonZeroU32, NonZeroU64};

use open_shen_common::proto::{
    ItemCount, MailAttachment, MailAttachmentState, MailBin, MailBody, MailImportance,
    MailSource as MailSourceBin,
};
use open_shen_data::OfflineOpRequestId;
use open_shen_protobuf::Message;
use open_shen_types::{ItemLimitType, UnixMillis};

use super::global::{GlobalMail, GlobalMailId};
use super::mailbox::{
    Attachment, CollectState, GrantReason, Importance, Mail, MailError, MailId, MailItem,
    MailSource, Mailbox, NewMail, ReadState,
};
use crate::proto::{GlobalMailBin, MailboxBin};

/// The client's `MailCollectState` numbers.
const NOT_COLLECTIBLE: u32 = 1;
const UNCOLLECTED: u32 = 2;
const COLLECTED: u32 = 3;

impl Mailbox {
    pub(crate) fn to_bin(&self) -> MailboxBin {
        MailboxBin {
            last_id: self.last_id,
            global_cursor: self.global_cursor,
            globals_above_cursor: self.globals_above_cursor.iter().copied().collect(),
            applied_op_seq: self.applied_op_seq,
            mails: self.mails().map(Mail::to_bin).collect(),
            ..MailboxBin::default()
        }
    }

    pub(crate) fn stored_len(&self) -> usize {
        self.to_bin().encoded_len()
    }

    /// A stored mail with id 0 is dropped; nothing ever writes one.
    pub(crate) fn from_bin(bin: MailboxBin) -> Self {
        let mails = bin
            .mails
            .into_iter()
            .filter_map(Mail::from_bin)
            .map(|mail| (mail.id, mail))
            .collect();

        Self {
            last_id: bin.last_id,
            global_cursor: bin.global_cursor,
            globals_above_cursor: bin.globals_above_cursor.into_iter().collect(),
            applied_op_seq: bin.applied_op_seq,
            mails,
        }
    }
}

impl Mail {
    /// What it adds to its mailbox's encoded `MailboxBin`.
    pub(crate) fn stored_len(&self) -> usize {
        let alone = MailboxBin {
            mails: vec![self.to_bin()],
            ..MailboxBin::default()
        };
        alone.encoded_len()
    }

    pub(crate) fn to_bin(&self) -> MailBin {
        let importance = match self.importance {
            Importance::Normal => MailImportance::NORMAL,
            Importance::Starred => MailImportance::STARRED,
        };
        let body = MailBody {
            content: self.content.clone(),
            items: self.items.iter().map(MailAttachment::from).collect(),
            importance,
            item_limit_type: self.item_limit.0,
            reason_type: self.reason.0,
            ..MailBody::default()
        };
        let (attachment, claim_request) = match self.attachment {
            Attachment::None => (MailAttachmentState::NONE, 0),
            Attachment::Unclaimed => (MailAttachmentState::UNCLAIMED, 0),
            Attachment::Claiming(request) => (MailAttachmentState::CLAIMING, request.0.get()),
            Attachment::Claimed => (MailAttachmentState::CLAIMED, 0),
        };
        let collect_state = match self.collect {
            CollectState::NotCollectible => NOT_COLLECTIBLE,
            CollectState::Uncollected => UNCOLLECTED,
            CollectState::Collected => COLLECTED,
        };
        let (source, global_id) = match self.source {
            MailSource::Game => (MailSourceBin::GAME, 0),
            MailSource::Admin => (MailSourceBin::ADMIN, 0),
            MailSource::Global(id) => (MailSourceBin::GLOBAL, id.0.get()),
        };

        MailBin {
            id: self.id.0.get(),
            body: Some(body),
            sent_at_ms: self.sent_at.0,
            expire_at_ms: self.expire_at.0,
            read: self.read == ReadState::Read,
            attachment,
            claim_request,
            collect_state,
            source,
            global_id,
            ..MailBin::default()
        }
    }

    fn from_bin(bin: MailBin) -> Option<Self> {
        let id = MailId(NonZeroU32::new(bin.id)?);
        let body = bin.body.unwrap_or_default();
        let importance = if body.importance == MailImportance::STARRED {
            Importance::Starred
        } else {
            Importance::Normal
        };
        let request = NonZeroU64::new(bin.claim_request).map(OfflineOpRequestId);
        let attachment = match (bin.attachment, request) {
            (MailAttachmentState::CLAIMING, Some(request)) => Attachment::Claiming(request),
            (MailAttachmentState::CLAIMING | MailAttachmentState::UNCLAIMED, _) => {
                Attachment::Unclaimed
            }
            (MailAttachmentState::CLAIMED, _) => Attachment::Claimed,
            _ => Attachment::None,
        };
        let collect = match bin.collect_state {
            UNCOLLECTED => CollectState::Uncollected,
            COLLECTED => CollectState::Collected,
            _ => CollectState::NotCollectible,
        };
        let global = NonZeroU32::new(bin.global_id).map(GlobalMailId);
        let source = match (bin.source, global) {
            (MailSourceBin::GLOBAL, Some(id)) => MailSource::Global(id),
            (MailSourceBin::ADMIN, _) => MailSource::Admin,
            _ => MailSource::Game,
        };

        Some(Self {
            id,
            content: body.content,
            items: body.items.into_iter().map(MailItem::from).collect(),
            sent_at: UnixMillis(bin.sent_at_ms),
            expire_at: UnixMillis(bin.expire_at_ms),
            importance,
            read: if bin.read {
                ReadState::Read
            } else {
                ReadState::Unread
            },
            attachment,
            collect,
            source,
            item_limit: ItemLimitType(body.item_limit_type),
            reason: GrantReason::of_body(body.reason_type),
        })
    }
}

impl From<&MailItem> for MailAttachment {
    fn from(item: &MailItem) -> Self {
        let count = ItemCount {
            item: item.item_id.0,
            count: item.count,
            ..ItemCount::default()
        };
        Self {
            item: Some(count),
            level: item.level,
            promote_level: item.promote_level,
            ..Self::default()
        }
    }
}

impl GlobalMail {
    /// `None` for id 0; `TooManyItems` for a body admin should never have stored.
    pub(crate) fn from_bin(
        bin: GlobalMailBin,
        default_days: u32,
    ) -> Result<Option<Self>, MailError> {
        let Some(id) = NonZeroU32::new(bin.id).map(GlobalMailId) else {
            return Ok(None);
        };
        let body = bin.mail.unwrap_or_default();
        let mail = NewMail::from_body(body, MailSource::Global(id), default_days)?;

        Ok(Some(Self {
            id,
            mail,
            begin_at: UnixMillis(bin.begin_at_ms),
            end_at: UnixMillis(bin.end_at_ms),
            created_before: UnixMillis(bin.created_before_ms),
            revoked: bin.revoked,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_common::proto::{MailText, mail_body};

    use super::*;
    use crate::mail::mailbox::tests::{NOW, id, item, new_mail, request};
    use crate::mail::mailbox::{MailCaps, MailUpdate};

    fn text(title: &str) -> Option<mail_body::Content> {
        let text = MailText {
            title: title.into(),
            ..MailText::default()
        };
        Some(mail_body::Content::Text(text))
    }

    #[test]
    fn a_mailbox_round_trips_through_its_bin() {
        let caps = MailCaps { normal: 10 };
        let global = GlobalMailId(NonZeroU32::new(77).unwrap());
        let mut mailbox = Mailbox::default();
        let sources = [
            MailSource::Game,
            MailSource::Admin,
            MailSource::Global(global),
        ];
        for source in sources {
            let mail = NewMail {
                content: text("hi"),
                source,
                item_limit: ItemLimitType::BLOSSOM_CHEST_DROP,
                ..new_mail(vec![MailItem {
                    level: 3,
                    ..item(201, 2)
                }])
            };
            mailbox.insert(mail, NOW, caps).unwrap();
        }
        mailbox.insert(new_mail(vec![]), NOW, caps).unwrap();
        mailbox
            .insert_from_op(12, new_mail(vec![]), NOW, caps)
            .unwrap();
        mailbox.update(MailUpdate::Star, &[id(1)]);
        mailbox.update(MailUpdate::MarkRead, &[id(2)]);
        mailbox.claim(&[id(2)], NOW, || request(99));
        mailbox.claim(&[id(3)], NOW, || request(98));
        mailbox.confirm(request(98));
        mailbox.global_cursor = 70;
        mailbox.globals_above_cursor.insert(77);

        let bin = mailbox.to_bin();
        assert_eq!(bin.last_id, 5);
        assert_eq!(bin.mails[0].body.as_ref().unwrap().expire_days, 0);
        assert_eq!(Mailbox::from_bin(bin), mailbox);
    }

    #[test]
    fn a_stored_collect_state_and_attachment_read_back() {
        let bin = MailBin {
            id: 3,
            sent_at_ms: 10,
            expire_at_ms: 20,
            attachment: MailAttachmentState::CLAIMING,
            claim_request: 0,
            collect_state: UNCOLLECTED,
            ..MailBin::default()
        };
        let empty = MailBin::default();
        let mailbox = Mailbox::from_bin(MailboxBin {
            mails: vec![bin, empty],
            ..MailboxBin::default()
        });

        let mail = mailbox.mail(id(3)).unwrap();
        assert_eq!(mail.attachment, Attachment::Unclaimed);
        assert_eq!(mail.collect, CollectState::Uncollected);
        assert_eq!(mail.expire_at, UnixMillis(20));
        assert_eq!(mailbox.mails().count(), 1);
    }

    #[test]
    fn a_stored_mail_with_no_reason_or_one_past_i32_reads_as_a_mail_attachment() {
        let stored = |id, reason_type| MailBin {
            id,
            body: Some(MailBody {
                reason_type,
                ..MailBody::default()
            }),
            ..MailBin::default()
        };
        let mailbox = Mailbox::from_bin(MailboxBin {
            mails: vec![stored(1, 0), stored(2, u32::MAX), stored(3, 55)],
            ..MailboxBin::default()
        });

        let reasons: Vec<GrantReason> = mailbox.mails().map(|mail| mail.reason).collect();
        assert_eq!(
            reasons,
            [
                GrantReason::MAIL_ATTACHMENT,
                GrantReason::MAIL_ATTACHMENT,
                GrantReason(55),
            ]
        );
    }

    #[test]
    fn a_global_mail_bin_becomes_a_global_mail_with_its_window() {
        let body = MailBody {
            content: text("event"),
            items: vec![MailAttachment::default(); 2],
            ..MailBody::default()
        };
        let bin = GlobalMailBin {
            id: 9,
            mail: Some(body),
            begin_at_ms: 100,
            end_at_ms: 200,
            created_before_ms: 50,
            ..GlobalMailBin::default()
        };
        let global = GlobalMail::from_bin(bin.clone(), 30).unwrap().unwrap();
        assert_eq!(global.id.0.get(), 9);
        assert_eq!(global.mail.source, MailSource::Global(global.id));
        assert_eq!(global.mail.lifetime, Duration::from_secs(30 * 24 * 60 * 60));
        assert_eq!(global.mail.items.len(), 2);
        let window = (global.begin_at, global.end_at, global.created_before);
        assert_eq!(window, (UnixMillis(100), UnixMillis(200), UnixMillis(50)));

        let unnumbered = GlobalMailBin { id: 0, ..bin };
        assert_eq!(GlobalMail::from_bin(unnumbered, 30), Ok(None));
    }
}
