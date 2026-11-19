use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use open_shen_data::BlockRecord;
use open_shen_types::{BlockId, Uid};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockPage {
    pub blocks: Vec<BlockRecord>,
    /// The `after_block_id` of the next page; `None` once a page came back short.
    pub next: Option<BlockId>,
}

/// `blocks` is what the store returned for a limit of `page_size`, ascending.
pub(crate) fn page(blocks: Vec<BlockRecord>, page_size: u32) -> BlockPage {
    let full = blocks.len() == page_size as usize;
    let next = blocks.last().filter(|_| full).map(|block| block.block_id);
    BlockPage { blocks, next }
}

/// Far past 031's login timeout; an older entry is a login whose last page went elsewhere.
const FORGET_AFTER: Duration = Duration::from_secs(60);

/// Pages per login seen whole on this instance; one with a page served elsewhere is dropped.
#[derive(Default)]
pub(crate) struct LoginPages {
    open: Mutex<HashMap<Uid, OpenLogin>>,
}

struct OpenLogin {
    pages: u32,
    started: Instant,
    /// The `after_block_id` the login's next page must ask for.
    next: BlockId,
}

impl LoginPages {
    /// `player.load`'s page; the login's page count when it was the only one.
    pub(crate) fn first(&self, uid: Uid, page: &BlockPage, now: Instant) -> Option<u32> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.remove(&uid);
        let Some(next) = page.next else {
            return Some(1);
        };
        open.retain(|_, login| now.duration_since(login.started) < FORGET_AFTER);
        open.insert(
            uid,
            OpenLogin {
                pages: 1,
                started: now,
                next,
            },
        );
        None
    }

    /// A `block.load` page after `after`; a page out of the login's order forgets the login.
    pub(crate) fn next(
        &self,
        uid: Uid,
        after: BlockId,
        page: &BlockPage,
        now: Instant,
    ) -> Option<u32> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let login = open.remove(&uid)?;
        if after != login.next || now.duration_since(login.started) >= FORGET_AFTER {
            return None;
        }
        let pages = login.pages + 1;
        let Some(next) = page.next else {
            return Some(pages);
        };
        open.insert(
            uid,
            OpenLogin {
                pages,
                next,
                ..login
            },
        );
        None
    }
}

#[cfg(test)]
mod tests {
    use open_shen_data::{BlobKind, DataVersion, SealedBlob};
    use open_shen_protobuf::Message;
    use open_shen_transport::HubConfig;
    use open_shen_transport::proto::{BlockData, LoadPlayerRsp};

    use super::*;
    use crate::config::MAX_BLOCK_PAGE;

    /// The envelope header cap plus its `u16` length prefix, pinned below.
    const ENVELOPE_ALLOWANCE: usize = 4096 + 2;

    fn blocks(ids: impl IntoIterator<Item = u32>) -> Vec<BlockRecord> {
        ids.into_iter()
            .map(|id| BlockRecord {
                block_id: BlockId(id),
                data_version: DataVersion(1),
                blob: SealedBlob::from_stored(Vec::new()),
            })
            .collect()
    }

    #[test]
    fn the_envelope_allowance_matches_the_transport_header_caps() {
        let envelope = include_str!("../../../crates/open-shen-transport/src/envelope.rs");
        assert!(envelope.contains("const LENGTH_PREFIX: usize = 2;"));
        assert!(envelope.contains("const MAX_HEADER_LEN: usize = 4096;"));
    }

    #[test]
    fn a_full_page_points_at_its_last_block() {
        let full = page(blocks([2, 5, 9]), 3);
        assert_eq!(full.next, Some(BlockId(9)));
        assert_eq!(full.blocks.len(), 3);
    }

    #[test]
    fn a_short_page_ends_the_paging() {
        assert_eq!(page(blocks([2, 5]), 3).next, None);
        assert_eq!(page(Vec::new(), 3).next, None);
    }

    fn full() -> BlockPage {
        page(blocks([1, 2]), 2)
    }

    fn full_after(last: u32) -> BlockPage {
        page(blocks([last - 1, last]), 2)
    }

    fn short() -> BlockPage {
        page(blocks([9]), 2)
    }

    #[test]
    fn a_login_whose_first_page_is_short_takes_one_page() {
        let (pages, now) = (LoginPages::default(), Instant::now());
        assert_eq!(pages.first(Uid(7), &short(), now), Some(1));
        assert_eq!(pages.next(Uid(7), BlockId(9), &short(), now), None);
    }

    #[test]
    fn a_login_counts_each_block_page_until_the_short_one() {
        let (pages, now) = (LoginPages::default(), Instant::now());
        assert_eq!(pages.first(Uid(7), &full(), now), None);
        assert_eq!(pages.next(Uid(7), BlockId(2), &full_after(4), now), None);
        assert_eq!(pages.next(Uid(8), BlockId(0), &short(), now), None);
        assert_eq!(pages.next(Uid(7), BlockId(4), &short(), now), Some(3));
        assert_eq!(pages.next(Uid(7), BlockId(9), &short(), now), None);
    }

    #[test]
    fn a_new_login_restarts_the_count_of_an_unfinished_one() {
        let (pages, now) = (LoginPages::default(), Instant::now());
        pages.first(Uid(7), &full(), now);
        pages.next(Uid(7), BlockId(2), &full_after(4), now);
        pages.first(Uid(7), &full(), now);
        assert_eq!(pages.next(Uid(7), BlockId(2), &short(), now), Some(2));
    }

    #[test]
    fn a_login_with_a_page_served_elsewhere_is_forgotten() {
        let (pages, now) = (LoginPages::default(), Instant::now());
        pages.first(Uid(7), &full(), now);
        assert_eq!(pages.next(Uid(7), BlockId(4), &short(), now), None);
        assert_eq!(pages.next(Uid(7), BlockId(2), &short(), now), None);
    }

    #[test]
    fn a_repeated_page_forgets_the_login() {
        let (pages, now) = (LoginPages::default(), Instant::now());
        pages.first(Uid(7), &full(), now);
        assert_eq!(pages.next(Uid(7), BlockId(2), &full_after(4), now), None);
        assert_eq!(pages.next(Uid(7), BlockId(2), &full_after(4), now), None);
        assert_eq!(pages.next(Uid(7), BlockId(4), &short(), now), None);
    }

    #[test]
    fn a_login_left_unfinished_is_forgotten_once_another_starts_later() {
        let pages = LoginPages::default();
        let (start, later) = (Instant::now(), Instant::now() + FORGET_AFTER);
        pages.first(Uid(7), &full(), start);
        pages.first(Uid(8), &full(), later);
        assert_eq!(pages.next(Uid(7), BlockId(2), &short(), later), None);
        assert_eq!(pages.next(Uid(8), BlockId(2), &short(), later), Some(2));
    }

    #[test]
    fn a_page_after_the_forget_age_is_not_counted() {
        let pages = LoginPages::default();
        let start = Instant::now();
        pages.first(Uid(7), &full(), start);
        let later = start + FORGET_AFTER;
        assert_eq!(pages.next(Uid(7), BlockId(2), &short(), later), None);
    }

    #[test]
    fn a_page_of_the_largest_block_page_fits_under_the_broker_cap() {
        let block = BlockData {
            block_id: u32::MAX,
            data_version: u32::MAX,
            blob: vec![0xff; BlobKind::Block.max_sealed()],
            ..BlockData::default()
        };
        let reply = LoadPlayerRsp {
            exists: true,
            data_version: u32::MAX,
            nickname: "x".repeat(64),
            level: u32::MAX,
            blob: vec![0xff; BlobKind::Player.max_sealed()],
            blocks: vec![block; MAX_BLOCK_PAGE as usize],
            next_block_id: u32::MAX,
            updated_at_ms: u64::MAX,
            created_at_ms: u64::MAX,
            ..LoadPlayerRsp::default()
        };
        let hub: HubConfig = toml::from_str("address = \"tcp:127.0.0.1:4222\"").unwrap();
        let cap = hub.max_payload_bytes;
        assert!(reply.encoded_len() + ENVELOPE_ALLOWANCE <= cap);
    }
}
