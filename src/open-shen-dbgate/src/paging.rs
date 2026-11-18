use open_shen_data::BlockRecord;
use open_shen_types::BlockId;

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
