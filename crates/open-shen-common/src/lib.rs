//! Internal protobuf shapes several crates share, package `open_shen.common`.

pub mod proto;

use open_shen_types::{ItemCount, Vec3};

impl From<Vec3> for proto::VecBin {
    fn from(value: Vec3) -> Self {
        Self {
            x: value.x,
            y: value.y,
            z: value.z,
            ..Self::default()
        }
    }
}

impl From<proto::VecBin> for Vec3 {
    fn from(value: proto::VecBin) -> Self {
        Self::new(value.x, value.y, value.z)
    }
}

impl From<ItemCount> for proto::ItemCount {
    fn from(value: ItemCount) -> Self {
        Self {
            item: value.item.into(),
            count: value.count,
            ..Self::default()
        }
    }
}

impl From<proto::ItemCount> for ItemCount {
    fn from(value: proto::ItemCount) -> Self {
        Self {
            item: value.item.into(),
            count: value.count,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_protobuf::Message;
    use open_shen_types::ItemId;

    use super::*;

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, proto::SCHEMA_LOCK);
    }

    #[test]
    fn links_metadata_yields_the_env_name_the_compiler_reads() {
        // Cargo names the variable DEP_<links>_<metadata key>, uppercased.
        assert!(include_str!("../Cargo.toml").contains("links = \"open_shen_common\""));
        assert!(include_str!("../build.rs").contains("cargo::metadata=proto_dir="));
        let compiler = include_str!("../../open-shen-protobuf-compiler/src/lib.rs");
        assert!(compiler.contains("\"DEP_OPEN_SHEN_COMMON_PROTO_DIR\""));
        assert!(compiler.contains("dir.join(\"common.proto\")"));
        let common = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/common.proto");
        assert!(common.is_file());
    }

    #[test]
    fn vec_bin_converts_to_and_from_vec3() {
        let position = Vec3::new(1.5, -200.25, 3.0);
        let bin = proto::VecBin::from(position);
        assert_eq!((bin.x, bin.y, bin.z), (1.5, -200.25, 3.0));
        assert_eq!(Vec3::from(bin), position);
    }

    #[test]
    fn vec_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x0d, 0x00, 0x00, 0x80, 0x3f, 0x15, 0x00, 0x00, 0x00, 0x40, 0x1d, 0x00, 0x00, 0x40,
            0xc0,
        ];
        let bin = proto::VecBin::decode(&bytes).unwrap();
        assert_eq!(Vec3::from(bin.clone()), Vec3::new(1.0, 2.0, -3.0));
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn count_bin_encoding_matches_the_golden_bytes() {
        let bytes = [0x08, 0xe9, 0x07, 0x10, 0x05];
        let bin = proto::CountBin::decode(&bytes).unwrap();
        assert_eq!((bin.key, bin.value), (1001, 5));
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn item_count_converts_to_and_from_the_types_item_count() {
        let stack = ItemCount {
            item: ItemId(104_003),
            count: 7,
        };
        let bin = proto::ItemCount::from(stack);
        assert_eq!((bin.item, bin.count), (104_003, 7));
        assert_eq!(ItemCount::from(bin), stack);
    }

    #[test]
    fn item_count_encoding_matches_the_golden_bytes() {
        let bytes = [0x08, 0xe9, 0x07, 0x10, 0x05];
        let bin = proto::ItemCount::decode(&bytes).unwrap();
        let stack = ItemCount {
            item: ItemId(1001),
            count: 5,
        };
        assert_eq!(ItemCount::from(bin.clone()), stack);
        assert_eq!(bin.encode_to_vec(), bytes);
    }
}
