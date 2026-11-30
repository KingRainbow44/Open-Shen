//! Mails the server sends on its own: the first-login mails and the bag overflow mails.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::intent::{
    MailAttachment, MailContent, MailImportance, OutgoingMail, SendMail, SendOverflowMail,
};
use open_shen_proto::game::ActionReasonType;
use open_shen_types::ItemCount;

/// Multi's `MailError::TooManyItems` past this.
pub const MAX_ATTACHMENTS: usize = 50;

/// The game fills it from `[game.mail]`.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct MailSettings {
    pub first_login: Vec<OutgoingMail>,
    pub overflow: MailContent,
    /// A `MailExcelConfigData` template per grant reason; a reason not listed uses `overflow`.
    pub overflow_by_reason: BTreeMap<ActionReasonType, MailContent>,
    pub overflow_expire_days: u32,
}

impl Default for MailSettings {
    fn default() -> Self {
        Self {
            first_login: Vec::new(),
            overflow: MailContent::Text {
                title: "Bag full".to_owned(),
                content: "These items did not fit in your bag.".to_owned(),
                sender: "System".to_owned(),
            },
            overflow_by_reason: BTreeMap::new(),
            overflow_expire_days: 30,
        }
    }
}

pub(crate) fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<MailSettings>();
}

pub(crate) fn on_first_login(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let mails = world.resource::<MailSettings>().first_login.clone();
    for mail in mails {
        request(world, SendMail { to: uid, mail });
    }
}

/// Chunks of at most `max` attachments, in input order, equal item ids merged up to `u32::MAX`.
pub(crate) fn split_items(items: &[ItemCount], max: usize) -> Vec<Vec<MailAttachment>> {
    let mut merged: Vec<MailAttachment> = Vec::new();
    for line in items {
        let added = merged
            .iter_mut()
            .rev()
            .find(|merged| merged.item == line.item)
            .and_then(|merged| {
                merged.count = merged.count.checked_add(line.count)?;
                Some(())
            });
        if added.is_none() {
            merged.push(MailAttachment {
                item: line.item,
                count: line.count,
                level: 0,
                promote_level: 0,
            });
        }
    }

    merged.chunks(max).map(<[MailAttachment]>::to_vec).collect()
}

/// The mails a refused reward batch becomes; the game sends each like an item-carrying `SendMail`.
pub fn overflow_mails(settings: &MailSettings, overflow: &SendOverflowMail) -> Vec<OutgoingMail> {
    let (content, expire_days) = match overflow.mail_config_id {
        0 => {
            let by_reason = settings.overflow_by_reason.get(&overflow.reason);
            let content = by_reason.unwrap_or(&settings.overflow).clone();
            (content, Some(settings.overflow_expire_days))
        }
        config_id => {
            let template = MailContent::Template {
                config_id,
                arguments: Vec::new(),
            };
            (template, None)
        }
    };
    let mail = |items| OutgoingMail {
        content: content.clone(),
        items,
        expire_days,
        importance: MailImportance::Normal,
        reason: overflow.reason,
        item_limit: overflow.item_limit,
    };

    split_items(&overflow.items, MAX_ATTACHMENTS)
        .into_iter()
        .map(mail)
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ItemId, ItemLimitType};

    use super::*;
    use crate::testing::{Harness, UID};

    fn line(item: u32, count: u32) -> ItemCount {
        ItemCount {
            item: ItemId(item),
            count,
        }
    }

    fn overflow(items: &[ItemCount], reason: ActionReasonType) -> SendOverflowMail {
        SendOverflowMail {
            uid: UID,
            items: items.to_vec(),
            reason,
            item_limit: ItemLimitType::NONE,
            mail_config_id: 0,
        }
    }

    fn welcome(title: &str, items: &[ItemCount]) -> OutgoingMail {
        OutgoingMail {
            content: MailContent::Text {
                title: title.to_owned(),
                content: String::new(),
                sender: "Paimon".to_owned(),
            },
            items: split_items(items, MAX_ATTACHMENTS).concat(),
            expire_days: None,
            importance: MailImportance::Normal,
            reason: ActionReasonType::NONE,
            item_limit: ItemLimitType::NONE,
        }
    }

    fn counted(items: &[MailAttachment]) -> Vec<(u32, u32)> {
        items.iter().map(|item| (item.item.0, item.count)).collect()
    }

    #[test]
    fn split_items_merges_equal_ids_and_keeps_chunks_at_fifty() {
        let mut items: Vec<ItemCount> = (1..=60).map(|id| line(id, 1)).collect();
        items.push(line(2, 4));
        items.push(line(1, 1));

        let chunks = split_items(&items, MAX_ATTACHMENTS);

        let sizes: Vec<usize> = chunks.iter().map(Vec::len).collect();
        assert_eq!(sizes, [50, 10]);
        assert_eq!(counted(&chunks[0][..3]), [(1, 2), (2, 5), (3, 1)]);
        assert_eq!(counted(&chunks[1][..1]), [(51, 1)]);
        assert!(split_items(&[], MAX_ATTACHMENTS).is_empty());

        let past_u32 = split_items(&[line(7, u32::MAX), line(7, 5)], MAX_ATTACHMENTS);
        assert_eq!(counted(&past_u32[0]), [(7, u32::MAX), (7, 5)]);
    }

    #[test]
    fn first_login_pushes_one_send_per_configured_mail() {
        let settings = MailSettings {
            first_login: vec![welcome("Welcome", &[line(201, 1600)]), welcome("Tips", &[])],
            ..MailSettings::default()
        };
        let mut harness = Harness::with_preset(move |world| {
            world.insert_resource(settings.clone());
        });
        harness.pushed();

        harness.first_login();

        let sends = harness.pushed().sends;
        let titles: Vec<_> = sends
            .iter()
            .map(|send| match &send.mail.content {
                MailContent::Text { title, .. } => (send.to, title.as_str()),
                MailContent::Template { .. } => panic!("text expected"),
            })
            .collect();
        assert_eq!(titles, [(UID, "Welcome"), (UID, "Tips")]);
        assert_eq!(counted(&sends[0].mail.items), [(201, 1600)]);
    }

    #[test]
    fn the_stock_config_has_no_first_login_mails() {
        let mut harness = Harness::new();
        harness.pushed();

        harness.first_login();

        assert!(MailSettings::default().first_login.is_empty());
        assert!(harness.pushed().sends.is_empty());
    }

    #[test]
    fn an_overflow_of_120_items_becomes_three_mails() {
        let items: Vec<ItemCount> = (1..=120).map(|id| line(id, 1)).collect();

        let mails = overflow_mails(
            &MailSettings::default(),
            &overflow(&items, ActionReasonType::GM),
        );

        let sizes: Vec<usize> = mails.iter().map(|mail| mail.items.len()).collect();
        assert_eq!(sizes, [50, 50, 20]);
        for mail in &mails {
            assert_eq!(mail.content, MailSettings::default().overflow);
            assert_eq!(mail.expire_days, Some(30));
        }
    }

    #[test]
    fn an_overflow_mail_carries_the_whole_batch() {
        let items = [line(11101, 1), line(201, 3), line(11101, 1)];

        let mails = overflow_mails(
            &MailSettings::default(),
            &overflow(&items, ActionReasonType::GM),
        );

        let [mail] = &mails[..] else {
            panic!("one mail expected, got {mails:?}");
        };
        assert_eq!(counted(&mail.items), [(11101, 2), (201, 3)]);
    }

    #[test]
    fn an_overflow_reason_with_a_template_uses_it() {
        let template = MailContent::Template {
            config_id: 1001,
            arguments: Vec::new(),
        };
        let settings = MailSettings {
            overflow_by_reason: BTreeMap::from([(ActionReasonType::GACHA, template.clone())]),
            overflow_expire_days: 7,
            ..MailSettings::default()
        };

        let gacha = overflow_mails(
            &settings,
            &overflow(&[line(201, 1)], ActionReasonType::GACHA),
        );
        let other = overflow_mails(&settings, &overflow(&[line(201, 1)], ActionReasonType::GM));

        assert_eq!(gacha[0].content, template);
        assert_eq!(gacha[0].expire_days, Some(7));
        assert_eq!(other[0].content, settings.overflow);
    }

    #[test]
    fn a_grant_naming_its_mail_takes_that_template_and_its_expiry_over_the_reason_s() {
        let by_reason = MailContent::Template {
            config_id: 1001,
            arguments: Vec::new(),
        };
        let settings = MailSettings {
            overflow_by_reason: BTreeMap::from([(ActionReasonType::GACHA, by_reason)]),
            ..MailSettings::default()
        };
        let named = SendOverflowMail {
            mail_config_id: 6,
            ..overflow(&[line(201, 1)], ActionReasonType::GACHA)
        };

        let mails = overflow_mails(&settings, &named);

        let template = MailContent::Template {
            config_id: 6,
            arguments: Vec::new(),
        };
        assert_eq!(mails[0].content, template);
        assert_eq!(mails[0].expire_days, None);
        assert_eq!(mails[0].reason, ActionReasonType::GACHA);
    }
}
