include!(concat!(env!("OUT_DIR"), "/open_shen.game.rs"));

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_protobuf::Message;

    use super::*;

    fn part(tag: &str, bytes: &[u8]) -> PartData {
        PartData {
            tag: tag.to_owned(),
            version: 1,
            bytes: bytes.to_vec(),
            ..PartData::default()
        }
    }

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, SCHEMA_LOCK);
    }

    #[test]
    fn player_data_encoding_matches_the_golden_bytes() {
        let bytes = [
            b"\x08\x01\x12\x1e\x0a\x16".as_slice(),
            b"game/offline-op-cursor",
            b"\x10\x01\x1a\x02\x08\x07",
        ]
        .concat();
        let data = PlayerData::decode(&bytes).unwrap();
        let expected = PlayerData {
            format: 1,
            parts: vec![part("game/offline-op-cursor", &[0x08, 0x07])],
            ..PlayerData::default()
        };

        assert_eq!(data, expected);
        assert_eq!(data.encode_to_vec(), bytes);
    }

    #[test]
    fn block_data_encoding_matches_the_golden_bytes() {
        let bytes = [
            b"\x08\x01\x12\x1d\x08\x07\x12\x19\x0a\x11".as_slice(),
            b"world-group/suite",
            b"\x10\x01\x1a\x02\x08\x01",
        ]
        .concat();
        let data = BlockData::decode(&bytes).unwrap();
        let group = GroupData {
            group_id: 7,
            parts: vec![part("world-group/suite", &[0x08, 0x01])],
            ..GroupData::default()
        };

        let expected = BlockData {
            format: 1,
            groups: vec![group],
            ..BlockData::default()
        };

        assert_eq!(data, expected);
        assert_eq!(data.encode_to_vec(), bytes);
    }

    #[test]
    fn home_data_encoding_matches_the_golden_bytes() {
        let bytes = [
            b"\x08\x01\x12\x1e\x0a\x16".as_slice(),
            b"feature-home/furniture",
            b"\x10\x01\x1a\x02\x08\x07",
        ]
        .concat();
        let data = HomeData::decode(&bytes).unwrap();
        let expected = HomeData {
            format: 1,
            parts: vec![part("feature-home/furniture", &[0x08, 0x07])],
            ..HomeData::default()
        };

        assert_eq!(data, expected);
        assert_eq!(data.encode_to_vec(), bytes);
    }
}
