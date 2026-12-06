//! The mailbox as multi last answered it, and the requests waiting for its first fetch.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{MailCollectState, MailData};
use open_shen_types::{ItemLimitType, UnixMillis};

/// Runtime only: refetched from multi on every spawn.
#[derive(Component, Debug, Default)]
pub struct MailboxCache {
    pub(crate) state: CacheState,
    mails: BTreeMap<u32, CachedMail>,
    pub(crate) waiting: Vec<Waiting>,
    /// Mail ids with a claim in flight.
    pub(crate) claiming: BTreeSet<u32>,
    pub(crate) next_transaction: u32,
    /// The latest fetch asked; a reply to an older one is dropped.
    pub(crate) fetch_gen: u32,
    /// A fetch landed since spawn, so a later one reports the mails it adds and drops.
    fetched: bool,
}

/// One mail in the client's shape, with the item limit type multi stored on it.
#[derive(Clone, Debug, Default)]
pub struct CachedMail {
    pub data: MailData,
    pub item_limit: ItemLimitType,
}

#[cfg(test)]
impl From<MailData> for CachedMail {
    fn from(data: MailData) -> Self {
        Self {
            data,
            item_limit: ItemLimitType::NONE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheState {
    #[default]
    Empty,
    Loading,
    Ready,
    Failed,
}

/// A mailbox request that arrived before the cache was ready.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Waiting {
    AllMailReq(HandlerCtx, Collected),
    AllMailNotify(Collected),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collected {
    Inbox,
    Collection,
}

impl Collected {
    pub(crate) fn from_flag(is_collected: bool) -> Self {
        if is_collected {
            Self::Collection
        } else {
            Self::Inbox
        }
    }

    pub(crate) fn flag(self) -> bool {
        self == Self::Collection
    }
}

impl MailboxCache {
    pub fn state(&self) -> CacheState {
        self.state
    }

    pub fn get(&self, id: u32) -> Option<&MailData> {
        self.mails.get(&id).map(|mail| &mail.data)
    }

    /// `NONE` for a mail the cache lacks.
    pub fn item_limit(&self, id: u32) -> ItemLimitType {
        self.mails
            .get(&id)
            .map_or(ItemLimitType::NONE, |mail| mail.item_limit)
    }

    /// Inserts or replaces by mail id, so a push and a refetch of one mail never duplicate.
    pub fn merge(&mut self, mails: impl IntoIterator<Item = CachedMail>) {
        for mail in mails {
            self.mails.insert(mail.data.mail_id, mail);
        }
    }

    pub fn remove(&mut self, ids: &[u32]) {
        for id in ids {
            self.mails.remove(id);
        }
    }

    /// (unclaimed attachments, unread) over unexpired inbox mails, for `ClientNewMailNotify`.
    pub fn counts(&self, now: UnixMillis) -> (u32, u32) {
        let inbox = self.list(Collected::Inbox, now);
        let unclaimed = inbox
            .iter()
            .filter(|mail| has_unclaimed_items(mail))
            .count();
        let unread = inbox.iter().filter(|mail| !mail.is_read).count();
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        (count(unclaimed), count(unread))
    }

    /// Unexpired mails of one tab, by mail id.
    pub fn list(&self, collected: Collected, now: UnixMillis) -> Vec<&MailData> {
        self.mails
            .values()
            .map(|mail| &mail.data)
            .filter(|mail| is_collected(mail) == collected.flag() && !is_expired(mail, now))
            .collect()
    }

    /// The mails this fetch adds and the ids it drops, none on the first since spawn.
    pub(crate) fn replace(&mut self, mails: Vec<CachedMail>) -> (Vec<CachedMail>, Vec<u32>) {
        let changed = if self.fetched {
            let added = mails
                .iter()
                .filter(|mail| !self.mails.contains_key(&mail.data.mail_id))
                .cloned()
                .collect();
            let kept: BTreeSet<u32> = mails.iter().map(|mail| mail.data.mail_id).collect();
            let dropped = self.mails.keys().filter(|id| !kept.contains(id)).copied();
            (added, dropped.collect())
        } else {
            (Vec::new(), Vec::new())
        };
        self.fetched = true;

        self.mails.clear();
        self.merge(mails);

        changed
    }
}

/// Multi drops an expired mail only on its next write, so reads filter it here.
pub(crate) fn is_expired(mail: &MailData, now: UnixMillis) -> bool {
    u64::from(mail.expire_time) * 1000 <= now.0
}

pub(crate) fn has_unclaimed_items(mail: &MailData) -> bool {
    !mail.item_list.is_empty() && !mail.is_attachment_got
}

fn is_collected(mail: &MailData) -> bool {
    mail.collect_state == MailCollectState::COLLECTIBLE_COLLECTED
}

/// Chunks of `size`; an empty list is one empty page.
pub(crate) fn pages<T>(items: &[T], size: usize) -> impl Iterator<Item = &[T]> {
    let empty = items.is_empty().then_some(items);
    empty.into_iter().chain(items.chunks(size))
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_proto::game::{EquipParam, MailItem, MailTextContent};

    use super::*;

    /// 2026-11-18 12:00 UTC.
    pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
    pub(crate) const NOW_SECS: u32 = 1_795_003_200;
    pub(crate) const DAY_SECS: u32 = 86_400;

    pub(crate) fn mail(id: u32) -> MailData {
        let text = MailTextContent {
            title: format!("mail {id}"),
            ..MailTextContent::default()
        };
        MailData {
            mail_id: id,
            mail_text_content: Some(text),
            send_time: NOW_SECS - DAY_SECS,
            expire_time: NOW_SECS + DAY_SECS,
            collect_state: MailCollectState::NOT_COLLECTIBLE,
            ..MailData::default()
        }
    }

    pub(crate) fn with_items(mut mail: MailData, items: &[(u32, u32)]) -> MailData {
        mail.item_list = items
            .iter()
            .map(|&(item_id, item_num)| MailItem {
                equip_param: Some(EquipParam {
                    item_id,
                    item_num,
                    ..EquipParam::default()
                }),
                ..MailItem::default()
            })
            .collect();
        mail
    }

    pub(crate) fn cached(mails: Vec<MailData>) -> Vec<CachedMail> {
        mails.into_iter().map(CachedMail::from).collect()
    }

    pub(crate) fn expired(mut mail: MailData) -> MailData {
        mail.expire_time = NOW_SECS;
        mail
    }

    fn ids(mails: &[&MailData]) -> Vec<u32> {
        mails.iter().map(|mail| mail.mail_id).collect()
    }

    #[test]
    fn merge_replaces_a_mail_with_the_same_id() {
        let mut cache = MailboxCache::default();
        cache.merge([mail(1), mail(2)].map(CachedMail::from));

        let mut read = mail(2);
        read.is_read = true;
        cache.merge([read.into()]);

        assert_eq!(ids(&cache.list(Collected::Inbox, NOW)), [1, 2]);
        assert!(cache.get(2).unwrap().is_read);

        cache.remove(&[1, 9]);
        assert_eq!(ids(&cache.list(Collected::Inbox, NOW)), [2]);
    }

    #[test]
    fn the_first_fetch_since_spawn_reports_no_added_mails() {
        let mut cache = MailboxCache::default();

        let (added, dropped) = cache.replace(cached(vec![mail(1), mail(2)]));

        assert!(added.is_empty());
        assert!(dropped.is_empty());
        assert_eq!(ids(&cache.list(Collected::Inbox, NOW)), [1, 2]);
    }

    #[test]
    fn a_later_fetch_reports_the_mails_it_adds_and_the_ids_it_drops() {
        let mut cache = MailboxCache::default();
        cache.replace(cached(vec![mail(1), mail(2)]));

        let mut read = mail(1);
        read.is_read = true;
        let (added, dropped) = cache.replace(cached(vec![read, mail(3)]));

        let added_ids: Vec<u32> = added.iter().map(|mail| mail.data.mail_id).collect();
        assert_eq!(added_ids, [3]);
        assert_eq!(dropped, [2]);
        assert_eq!(ids(&cache.list(Collected::Inbox, NOW)), [1, 3]);
        assert!(cache.get(1).unwrap().is_read);
    }

    #[test]
    fn counts_ignore_expired_and_collected_mails() {
        let mut collected = with_items(mail(4), &[(201, 1)]);
        collected.collect_state = MailCollectState::COLLECTIBLE_COLLECTED;
        let mut claimed = with_items(mail(5), &[(201, 1)]);
        claimed.is_attachment_got = true;
        claimed.is_read = true;
        let mut cache = MailboxCache::default();
        let mails = [
            mail(1),
            with_items(mail(2), &[(201, 1)]),
            expired(with_items(mail(3), &[(201, 1)])),
            collected,
            claimed,
        ];
        cache.merge(mails.map(CachedMail::from));

        assert_eq!(cache.counts(NOW), (1, 2));
    }

    #[test]
    fn list_splits_inbox_from_collection() {
        let mut collected = mail(2);
        collected.collect_state = MailCollectState::COLLECTIBLE_COLLECTED;
        let mut uncollected = mail(3);
        uncollected.collect_state = MailCollectState::COLLECTIBLE_UNCOLLECTED;
        let mut cache = MailboxCache::default();
        let mails = [mail(1), collected, uncollected, expired(mail(4))];
        cache.merge(mails.map(CachedMail::from));

        assert_eq!(ids(&cache.list(Collected::Inbox, NOW)), [1, 3]);
        assert_eq!(ids(&cache.list(Collected::Collection, NOW)), [2]);
    }

    #[test]
    fn a_mail_expires_at_its_expire_time() {
        let mut lasting = mail(1);
        lasting.expire_time = NOW_SECS + 1;

        assert!(!is_expired(&lasting, NOW));
        assert!(is_expired(&expired(mail(1)), NOW));
    }

    #[test]
    fn pages_of_an_empty_list_are_one_empty_page() {
        let empty: [u32; 0] = [];
        let pages_of_empty: Vec<&[u32]> = pages(&empty, 100).collect();
        assert_eq!(pages_of_empty, [&[] as &[u32]]);

        let items: Vec<u32> = (0..250).collect();
        let sizes: Vec<usize> = pages(&items, 100).map(<[u32]>::len).collect();
        assert_eq!(sizes, [100, 100, 50]);
    }
}
