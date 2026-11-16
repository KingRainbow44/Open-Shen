//! Imports the real `open-shen-common` through its `links` metadata, as every service crate will.

pub mod proto;

#[cfg(test)]
mod tests {
    use open_shen_common::proto::ItemCount;
    use open_shen_protobuf::Message;

    use super::proto::DropNotify;

    #[test]
    fn common_import_resolves_through_the_links_metadata() {
        let bytes = [0x0a, 0x05, 0x08, 0xe9, 0x07, 0x10, 0x05];
        let notify = DropNotify::decode(&bytes).unwrap();
        let item = notify.item.clone().unwrap_or_default();
        assert_eq!(
            item,
            ItemCount {
                item: 1001,
                count: 5,
                ..ItemCount::default()
            }
        );
        assert_eq!(notify.encode_to_vec(), bytes);
    }
}
