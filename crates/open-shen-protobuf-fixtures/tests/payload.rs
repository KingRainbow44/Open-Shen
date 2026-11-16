use std::collections::BTreeMap;

use open_shen_protobuf::Message;
use open_shen_protobuf_fixtures::game::combat_invoke_entry::CombatData;
use open_shen_protobuf_fixtures::game::{
    CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, EntityMoveInfo,
    EvtBeingHitInfo, Vector,
};
use open_shen_protobuf_fixtures::{MessageKind, Packet, Version};

/// `(Avatar, 1)` in the neutral layout.
const AVATAR_ONE: u32 = 0x0800_0001;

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
fn shared_payload_message_uses_the_shared_codec_in_every_version() {
    let entry = CombatInvokeEntry {
        combat_data: CombatData::SetPos(Vector {
            x: 1.0,
            ..Vector::default()
        }),
        ..CombatInvokeEntry::default()
    };
    for version in Version::ALL {
        let bytes = encode(*version, notify(vec![entry.clone()]));
        assert_eq!(decode(*version, &bytes), notify(vec![entry.clone()]));
    }
}
