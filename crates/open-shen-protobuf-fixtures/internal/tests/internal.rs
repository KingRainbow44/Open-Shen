use std::collections::BTreeMap;
use std::path::Path;

use open_shen_common::proto::ItemCount;
use open_shen_protobuf::Message;
use open_shen_protobuf_fixtures_internal::proto::{GrantItemsReq, GrantItemsRsp, ReplyStatus};

fn item(item: u32, count: u32) -> ItemCount {
    ItemCount {
        item,
        count,
        ..ItemCount::default()
    }
}

#[test]
fn internal_message_re_emits_unknown_fields() {
    let bytes = [0x08, 0x01, 0x10, 0x07, 0xa0, 0x06, 0x09];
    let rsp = GrantItemsRsp::decode(&bytes).unwrap();
    assert_eq!(rsp.status, ReplyStatus::OK);
    assert_eq!(rsp.unknown_fields.iter().count(), 2);
    assert_eq!(rsp.encode_to_vec(), bytes);
    assert_eq!(rsp.encoded_len(), bytes.len());
}

#[test]
fn common_messages_round_trip_through_an_internal_message() {
    let req = GrantItemsReq {
        uid: 9,
        items: vec![item(1, 2), ItemCount::default()],
        first: Some(item(3, 4)),
        by_slot: BTreeMap::from([(1, item(5, 6))]),
        ..GrantItemsReq::default()
    };
    let bytes = req.encode_to_vec();
    assert_eq!(&bytes[..2], [0x08, 0x09]);
    assert_eq!(GrantItemsReq::decode(&bytes), Ok(req.clone()));
    assert_eq!(GrantItemsReq::from_dynamic(req.to_dynamic()), req);
}

#[test]
fn schema_matches_the_lock_file() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
    open_shen_protobuf_compiler::lock::check(
        &path,
        open_shen_protobuf_fixtures_internal::proto::SCHEMA_LOCK,
    );
}
