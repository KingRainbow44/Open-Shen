use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use open_shen_protobuf::reflect::{
    DynamicMessage, EncodeDrops, Numbering, encode_dynamic, merge_dynamic,
};
use open_shen_protobuf::{DecodeError, Message, Reader};
use open_shen_protobuf_fixtures::game::combat_invoke_entry::CombatData;
use open_shen_protobuf_fixtures::game::payload_node::Body;
use open_shen_protobuf_fixtures::game::{
    CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, EntityMoveInfo,
    EvtBeingHitInfo, NodeArgument, PayloadNode, Vector,
};
use open_shen_protobuf_fixtures::{DESCRIPTORS, MessageKind, Packet, Version};

/// `(Avatar, 1)` in the neutral layout.
const AVATAR_ONE: u32 = 0x0800_0001;

/// Drop counters are process-wide per version, so the tests that read them take turns.
static DROPS: Mutex<()> = Mutex::new(());

fn drops_turn() -> MutexGuard<'static, ()> {
    DROPS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn numbering(version: Option<Version>) -> Numbering<'static> {
    let (set, entity_id_shift) = match version {
        None => (&DESCRIPTORS, None),
        Some(Version::V98) => (&open_shen_protobuf_fixtures_v98::DESCRIPTORS, Some(21)),
        Some(Version::V99) => (&open_shen_protobuf_fixtures_v99::DESCRIPTORS, Some(27)),
    };
    Numbering {
        set,
        entity_id_shift,
        origin: version.map_or(0, Version::origin),
    }
}

fn reflective_encode(
    version: Version,
    message: &CombatInvocationsNotify,
) -> (Vec<u8>, EncodeDrops) {
    let mut out = Vec::new();
    let index = CombatInvocationsNotify::descriptor().1;
    let drops = encode_dynamic(
        &numbering(Some(version)),
        index,
        &message.to_dynamic(),
        &mut out,
    );
    (out, drops)
}

fn reflective_decode(version: Option<Version>, bytes: &[u8]) -> CombatInvocationsNotify {
    let mut dynamic = DynamicMessage::default();
    let index = CombatInvocationsNotify::descriptor().1;
    merge_dynamic(
        &numbering(version),
        index,
        &mut dynamic,
        &mut Reader::new(bytes),
    )
    .expect("decodes");
    CombatInvocationsNotify::from_dynamic(dynamic)
}

fn node(body: Body) -> PayloadNode {
    PayloadNode {
        body,
        ..PayloadNode::default()
    }
}

fn hit(attacker_id: u32, damage: f32) -> CombatInvokeEntry {
    CombatInvokeEntry {
        combat_data: CombatData::EvtBeingHit(EvtBeingHitInfo {
            attacker_id,
            damage,
            ..EvtBeingHitInfo::default()
        }),
        ..CombatInvokeEntry::default()
    }
}

fn raw(argument: CombatTypeArgument, origin: u16, bytes: &[u8]) -> CombatInvokeEntry {
    CombatInvokeEntry {
        combat_data: CombatData::Raw {
            argument,
            origin,
            bytes: bytes.to_vec(),
        },
        ..CombatInvokeEntry::default()
    }
}

fn notify(invoke_list: Vec<CombatInvokeEntry>) -> CombatInvocationsNotify {
    CombatInvocationsNotify {
        invoke_list,
        ..CombatInvocationsNotify::default()
    }
}

fn encode(version: Version, message: CombatInvocationsNotify) -> Vec<u8> {
    let mut out = Vec::new();
    version
        .encode(&message.into(), &mut out)
        .expect("every fixture version has the notify");
    out
}

fn decode(version: Version, bytes: &[u8]) -> CombatInvocationsNotify {
    let cmd_id = version
        .cmd_id(MessageKind::CombatInvocationsNotify)
        .expect("every fixture version has the notify");
    let packet = version.decode(cmd_id, bytes).expect("decodes");
    CombatInvocationsNotify::try_from(packet).expect("decodes as the notify")
}

/// One entry inside `invoke_list`, at the given version's field number.
fn listed(version: Version, entry: &[u8]) -> Vec<u8> {
    let tag = match version {
        Version::V98 => 0x0a,
        Version::V99 => 0x1a,
    };
    [&[tag, entry.len() as u8][..], entry].concat()
}

fn base_entry(entry: &CombatInvokeEntry) -> Vec<u8> {
    entry.encode_to_vec()
}

#[test]
fn payload_and_selector_are_written_in_field_order() {
    let entry = CombatInvokeEntry {
        forward_type: 3,
        ..hit(0, 1.0)
    };
    let base = [0x0a, 0x05, 0x15, 0, 0, 0x80, 0x3f, 0x10, 0x01, 0x18, 0x03];
    assert_eq!(base_entry(&entry), base);
    let v99 = [0x32, 0x05, 0x0d, 0, 0, 0x80, 0x3f, 0x10, 0x01, 0x08, 0x03];
    assert_eq!(
        encode(Version::V99, notify(vec![entry])),
        listed(Version::V99, &v99),
        "base field order, not v99 number order"
    );
}

#[test]
fn empty_default_payload_writes_nothing() {
    let entry = CombatInvokeEntry::default();
    let empty = CombatData::Raw {
        argument: CombatTypeArgument::NONE,
        origin: 0,
        bytes: Vec::new(),
    };
    assert_eq!(entry.combat_data, empty);
    assert_eq!(base_entry(&entry), []);
    assert_eq!(encode(Version::V99, notify(vec![entry])), [0x1a, 0x00]);

    let typed_empty = hit(0, 0.0);
    assert_eq!(base_entry(&typed_empty), [0x10, 0x01]);
    assert_eq!(CombatInvokeEntry::decode(&[0x10, 0x01]), Ok(typed_empty));
}

#[test]
fn combat_payload_decodes_to_its_typed_variant() {
    let selector_first = [0x10, 0x01, 0x32, 0x05, 0x0d, 0, 0, 0x80, 0x3f];
    let decoded = decode(Version::V99, &listed(Version::V99, &selector_first));
    assert_eq!(decoded, notify(vec![hit(0, 1.0)]));
    let payload_first = [0x32, 0x05, 0x0d, 0, 0, 0x80, 0x3f, 0x10, 0x01];
    let decoded = decode(Version::V99, &listed(Version::V99, &payload_first));
    assert_eq!(decoded, notify(vec![hit(0, 1.0)]));
    assert_eq!(
        decoded.invoke_list[0].combat_data.argument(),
        CombatTypeArgument::EVT_BEING_HIT
    );

    let moved = [0x32, 0x02, 0x20, 0x07, 0x10, 0x02];
    let decoded = decode(Version::V99, &listed(Version::V99, &moved));
    let expected = CombatData::EntityMove(EntityMoveInfo {
        scene_time: 7,
        ..EntityMoveInfo::default()
    });
    assert_eq!(decoded.invoke_list[0].combat_data, expected);

    let json = Packet::from(notify(vec![hit(0, 1.0)])).to_json();
    let typed = r#""combat_data":{"argument":"EVT_BEING_HIT","message":{"damage":1}}"#;
    assert!(json.contains(typed), "{json}");
}

#[test]
fn malformed_inner_payload_fails_the_decode() {
    let bytes = listed(Version::V99, &[0x32, 0x01, 0xff, 0x10, 0x01]);
    let cmd_id = Version::V99
        .cmd_id(MessageKind::CombatInvocationsNotify)
        .unwrap();
    assert!(Version::V99.decode(cmd_id, &bytes).is_err());
}

#[test]
fn unmapped_payload_argument_stays_raw_with_the_decoding_versions_origin() {
    let face = [0x32, 0x01, 0xff, 0x10, 0x03];
    let decoded = decode(Version::V99, &listed(Version::V99, &face));
    let expected = raw(CombatTypeArgument::FACE_TO_DIR, 99, &[0xff]);
    assert_eq!(decoded, notify(vec![expected]));

    let moved_in_v98 = [0x12, 0x02, 0x08, 0x05, 0x08, 0x02];
    let decoded = decode(Version::V98, &listed(Version::V98, &moved_in_v98));
    let expected = raw(CombatTypeArgument::ENTITY_MOVE, 98, &[0x08, 0x05]);
    assert_eq!(decoded, notify(vec![expected]), "v98 lacks EntityMoveInfo");

    let empty = decode(Version::V99, &listed(Version::V99, &[0x10, 0x03]));
    let expected = raw(CombatTypeArgument::FACE_TO_DIR, 0, &[]);
    assert_eq!(empty, notify(vec![expected]), "an empty raw has no origin");
}

#[test]
fn raw_payload_from_another_version_is_left_out_of_the_receivers_encoding() {
    let face = CombatTypeArgument::FACE_TO_DIR;
    let kept = CombatInvokeEntry {
        forward_type: 1,
        ..CombatInvokeEntry::default()
    };
    let sent = CombatInvocationsNotify {
        invoke_list: vec![raw(face, 98, &[1]), hit(0, 2.0), raw(face, 98, &[])],
        last: Some(raw(face, 98, &[2])),
        by_id: BTreeMap::from([(1, raw(face, 98, &[3])), (2, kept.clone())]),
        ..CombatInvocationsNotify::default()
    };
    let received = CombatInvocationsNotify {
        invoke_list: vec![hit(0, 2.0), raw(face, 0, &[])],
        last: None,
        by_id: BTreeMap::from([(2, kept)]),
        ..CombatInvocationsNotify::default()
    };
    let _turn = drops_turn();
    let before = Version::V99.encode_drops().raw_entries;
    let bytes = encode(Version::V99, sent);
    assert_eq!(Version::V99.encode_drops().raw_entries - before, 3);
    assert_eq!(bytes, encode(Version::V99, received.clone()));
    assert_eq!(decode(Version::V99, &bytes), received);
}

#[test]
fn raw_payload_is_kept_for_a_receiver_on_the_same_version() {
    let bytes = listed(Version::V98, &[0x12, 0x02, 0x08, 0x05, 0x08, 0x02]);
    let decoded = decode(Version::V98, &bytes);
    assert_eq!(encode(Version::V98, decoded), bytes);
}

#[test]
fn base_numbered_raw_payload_reaches_no_version() {
    let _turn = drops_turn();
    let sent = notify(vec![raw(CombatTypeArgument::FACE_TO_DIR, 0, &[1])]);
    let counted = EncodeDrops {
        raw_entries: 1,
        entity_ids: 0,
    };
    for version in [Version::V98, Version::V99] {
        let before = version.encode_drops().raw_entries;
        let bytes = encode(version, sent.clone());
        assert_eq!(version.encode_drops().raw_entries - before, 1);
        assert_eq!(bytes, encode(version, notify(Vec::new())));
        assert_eq!(reflective_encode(version, &sent), (bytes, counted));
    }
}

#[test]
fn raw_payload_origin_survives_a_base_round_trip() {
    let bytes = listed(Version::V98, &[0x12, 0x02, 0x08, 0x05, 0x08, 0x02]);
    let packet = Packet::from(decode(Version::V98, &bytes));
    let mut base = Vec::new();
    packet.encode_base(&mut base);
    let origin = [0xf8, 0xff, 0xff, 0xff, 0x0f, 98];
    let entry = [&[0x0a, 0x02, 0x08, 0x05, 0x10, 0x02][..], &origin].concat();
    assert_eq!(base, [&[0x0a, entry.len() as u8][..], &entry].concat());
    let back = Packet::decode_base(MessageKind::CombatInvocationsNotify, &base).unwrap();
    assert_eq!(back, packet);
}

#[test]
fn unknown_fields_inside_a_typed_payload_cross_base_back_to_their_version() {
    // Hit: damage 1.0, unknown 9 = 7. Entry: the hit, `EVT_BEING_HIT`, unknown 5 = 3.
    let inner = [0x0d, 0, 0, 0x80, 0x3f, 0x48, 0x07];
    let entry = [
        &[0x32, inner.len() as u8][..],
        &inner,
        &[0x10, 0x01, 0x28, 0x03],
    ]
    .concat();
    let bytes = listed(Version::V99, &entry);
    let packet = Packet::from(decode(Version::V99, &bytes));
    let mut base = Vec::new();
    packet.encode_base(&mut base);
    let back = Packet::decode_base(MessageKind::CombatInvocationsNotify, &base).unwrap();
    assert_eq!(back, packet);

    let mut out = Vec::new();
    Version::V99.encode(&back, &mut out).unwrap();
    assert_eq!(out, bytes);
    let without = CombatInvocationsNotify::try_from(back).unwrap();
    assert_eq!(
        encode(Version::V98, without),
        encode(Version::V98, notify(vec![hit(0, 1.0)]))
    );
    let reflected = reflective_decode(Some(Version::V99), &bytes);
    assert_eq!(reflective_encode(Version::V99, &reflected).0, bytes);
    assert_eq!(Packet::from(reflective_decode(None, &base)), packet);
}

#[test]
fn payload_decoded_from_one_version_re_encodes_with_the_other_versions_numbers() {
    let sent = notify(vec![hit(AVATAR_ONE, 1.0)]);
    let decoded = decode(Version::V98, &encode(Version::V98, sent.clone()));
    assert_eq!(decoded, sent);
    let mut id = vec![0x10];
    open_shen_protobuf::encode::put_varint(&mut id, u64::from(AVATAR_ONE));
    let inner = [&id[..], &[0x0d, 0, 0, 0x80, 0x3f]].concat();
    let entry = [&[0x32, inner.len() as u8][..], &inner, &[0x10, 0x01]].concat();
    assert_eq!(encode(Version::V99, decoded), listed(Version::V99, &entry));
}

#[test]
fn entity_id_inside_a_mapped_payload_is_shifted() {
    let entry = [0x12, 0x05, 0x18, 0x81, 0x80, 0x80, 0x01, 0x08, 0x01];
    let sent = notify(vec![hit(AVATAR_ONE, 0.0)]);
    assert_eq!(
        encode(Version::V98, sent.clone()),
        listed(Version::V98, &entry)
    );
    assert_eq!(decode(Version::V98, &listed(Version::V98, &entry)), sent);
    let mut neutral = vec![0x0a, 0x05, 0x08];
    open_shen_protobuf::encode::put_varint(&mut neutral, u64::from(AVATAR_ONE));
    assert!(base_entry(&hit(AVATAR_ONE, 0.0)).starts_with(&neutral));
}

#[test]
fn shared_payload_message_is_written_in_its_one_numbering_in_every_version() {
    let position = Vector {
        x: 1.0,
        ..Vector::default()
    };
    let entry = CombatInvokeEntry {
        combat_data: CombatData::SetPos(position.clone()),
        ..CombatInvokeEntry::default()
    };
    let inner = [0x0d, 0, 0, 0x80, 0x3f];
    assert_eq!(position.encode_to_vec(), inner);
    for (version, payload_tag, selector_tag) in
        [(Version::V98, 0x12, 0x08), (Version::V99, 0x32, 0x10)]
    {
        let wire = [&[payload_tag, 0x05][..], &inner, &[selector_tag, 0x04]].concat();
        let bytes = encode(version, notify(vec![entry.clone()]));
        assert_eq!(bytes, listed(version, &wire), "{version:?}");
        assert_eq!(decode(version, &bytes), notify(vec![entry.clone()]));
    }
}

#[test]
fn entity_id_left_out_of_an_otherwise_empty_payload_is_counted_on_both_paths() {
    let _turn = drops_turn();
    let too_wide = 1 << 27 | 1 << 21;
    let sent = notify(vec![hit(too_wide, 0.0)]);
    let before = Version::V98.encode_drops().entity_ids;
    let bytes = encode(Version::V98, sent.clone());
    assert_eq!(Version::V98.encode_drops().entity_ids - before, 1);
    assert_eq!(bytes, listed(Version::V98, &[0x08, 0x01]));
    let counted = EncodeDrops {
        raw_entries: 0,
        entity_ids: 1,
    };
    assert_eq!(reflective_encode(Version::V98, &sent), (bytes, counted));
}

#[test]
fn raw_payload_from_another_version_inside_a_typed_payload_is_left_out() {
    let _turn = drops_turn();
    let from_v98 = Body::Raw {
        argument: NodeArgument::OPAQUE,
        origin: 98,
        bytes: vec![1],
    };
    let sent = CombatInvocationsNotify {
        tree: Some(node(Body::Child(Box::new(node(from_v98))))),
        ..CombatInvocationsNotify::default()
    };
    let before = Version::V99.encode_drops().raw_entries;
    let bytes = encode(Version::V99, sent.clone());
    assert_eq!(Version::V99.encode_drops().raw_entries - before, 1);
    assert_eq!(
        bytes,
        [0x22, 0x02, 0x08, 0x01],
        "the selector stays, the payload is absent"
    );
    let counted = EncodeDrops {
        raw_entries: 1,
        entity_ids: 0,
    };
    assert_eq!(reflective_encode(Version::V99, &sent), (bytes, counted));
}

#[test]
fn selector_only_chunk_keeps_the_earlier_payload() {
    let expected = CombatInvocationsNotify {
        last: Some(hit(0, 1.0)),
        ..CombatInvocationsNotify::default()
    };
    let first = [0x0a, 0x05, 0x15, 0, 0, 0x80, 0x3f, 0x10, 0x01];
    let base = [&[0x12, 0x09][..], &first, &[0x12, 0x02, 0x10, 0x01]].concat();
    assert_eq!(CombatInvocationsNotify::decode(&base), Ok(expected.clone()));
    assert_eq!(reflective_decode(None, &base), expected);

    let first = [0x32, 0x05, 0x0d, 0, 0, 0x80, 0x3f, 0x10, 0x01];
    let v99 = [&[0x0a, 0x09][..], &first, &[0x0a, 0x02, 0x10, 0x01]].concat();
    assert_eq!(decode(Version::V99, &v99), expected);
    assert_eq!(reflective_decode(Some(Version::V99), &v99), expected);
}

#[test]
fn selector_only_chunk_with_another_argument_starts_an_empty_payload() {
    let expected = CombatInvocationsNotify {
        last: Some(CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo::default()),
            ..CombatInvokeEntry::default()
        }),
        ..CombatInvocationsNotify::default()
    };
    let first = [0x0a, 0x05, 0x15, 0, 0, 0x80, 0x3f, 0x10, 0x01];
    let base = [&[0x12, 0x09][..], &first, &[0x12, 0x02, 0x10, 0x02]].concat();
    assert_eq!(CombatInvocationsNotify::decode(&base), Ok(expected.clone()));
    assert_eq!(reflective_decode(None, &base), expected);
}

#[test]
fn version_without_the_payload_field_decodes_the_selector_as_an_empty_payload() {
    let child = decode(Version::V98, &[0x1a, 0x02, 0x08, 0x01]);
    let expected = CombatInvocationsNotify {
        tree: Some(node(Body::Child(Box::default()))),
        ..CombatInvocationsNotify::default()
    };
    assert_eq!(child, expected);
    assert_eq!(
        reflective_decode(Some(Version::V98), &[0x1a, 0x02, 0x08, 0x01]),
        expected
    );

    let opaque = decode(Version::V98, &[0x1a, 0x02, 0x08, 0x02]);
    let expected = CombatInvocationsNotify {
        tree: Some(node(Body::Raw {
            argument: NodeArgument::OPAQUE,
            origin: 0,
            bytes: Vec::new(),
        })),
        ..CombatInvocationsNotify::default()
    };
    assert_eq!(opaque, expected);
    assert_eq!(
        reflective_decode(Some(Version::V98), &[0x1a, 0x02, 0x08, 0x02]),
        expected
    );
}

#[test]
fn base_origin_wider_than_16_bits_fails_the_decode() {
    let mut entry = vec![0x0a, 0x01, 0x01, 0x10, 0x03, 0xf8, 0xff, 0xff, 0xff, 0x0f];
    open_shen_protobuf::encode::put_varint(&mut entry, 65_536 + 98);
    let wide = Err(DecodeError::InvalidOrigin {
        origin: 65_536 + 98,
    });
    assert_eq!(CombatInvokeEntry::decode(&entry), wide);
    let mut dynamic = DynamicMessage::default();
    let index = CombatInvokeEntry::descriptor().1;
    let reflective = merge_dynamic(
        &numbering(None),
        index,
        &mut dynamic,
        &mut Reader::new(&entry),
    );
    assert_eq!(reflective, wide.map(|_: CombatInvokeEntry| ()));
}
