use std::collections::BTreeMap;

use open_shen_protobuf::{CmdId, DecodeError, Message, UnknownValue};
use open_shen_protobuf_fixtures::game::misc_notify::Pick;
use open_shen_protobuf_fixtures::game::scene_entity_info::{Entity, Motion};
use open_shen_protobuf_fixtures::game::{
    AvatarInfo, EnterSceneDoneRsp, EnterType, EntityOwner, MiscNotify, OnlyInV99Req, PingReq,
    PingRsp, QueryRegionRsp, SceneEntityAppearNotify, SceneEntityInfo, TreeNode, TreeNotify,
    Vector,
};
use open_shen_protobuf_fixtures::{
    MessageKind, Packet, ProtoError, StandaloneRef, Version, client_codes,
};

/// `(Avatar, 1)` in the neutral layout.
const AVATAR_ONE: u32 = 0x0800_0001;

fn encode(version: Version, packet: impl Into<Packet>) -> (CmdId, Vec<u8>) {
    let mut out = Vec::new();
    let cmd_id = version.encode(&packet.into(), &mut out).expect("encodes");

    (cmd_id, out)
}

fn base(packet: impl Into<Packet>) -> Vec<u8> {
    let mut out = Vec::new();
    packet.into().encode_base(&mut out);

    out
}

fn ping_seq(seq: u32) -> PingReq {
    PingReq { seq, ..PingReq::default() }
}

fn appear(entity: SceneEntityInfo) -> SceneEntityAppearNotify {
    SceneEntityAppearNotify {
        entity_list: vec![entity],
        ..SceneEntityAppearNotify::default()
    }
}

/// The body of the single `SceneEntityInfo` inside an encoded `SceneEntityAppearNotify`.
fn entity_body(bytes: &[u8]) -> &[u8] {
    assert_eq!(bytes[1] as usize, bytes.len() - 2, "one short entity entry");
    &bytes[2..]
}

#[test]
fn version_encode_uses_version_field_numbers() {
    assert_eq!(
        encode(Version::V99, ping_seq(150)),
        (CmdId(101), vec![0x20, 0x96, 0x01])
    );
    assert_eq!(encode(Version::V98, ping_seq(150)).1, [0x40, 0x96, 0x01]);
}

#[test]
fn base_encode_uses_base_field_numbers() {
    assert_eq!(base(ping_seq(150)), [0x10, 0x96, 0x01]);
    let decoded = Packet::decode_base(MessageKind::PingReq, &[0x10, 0x96, 0x01]).unwrap();
    assert_eq!(decoded, ping_seq(150).into());
}

#[test]
fn repeated_scalars_are_written_packed() {
    let ping = PingReq { values: vec![1, 2, 3], ..PingReq::default() };
    assert_eq!(base(ping.clone()), [0x32, 0x03, 0x01, 0x02, 0x03]);
    assert_eq!(ping.encode_to_vec(), [0x32, 0x03, 0x01, 0x02, 0x03]);
    assert_eq!(PingReq::decode(&[0x32, 0x03, 0x01, 0x02, 0x03]), Ok(ping));
}

#[test]
fn unpacked_repeated_scalars_are_accepted_on_decode() {
    let decoded = PingReq::decode(&[0x30, 0x01, 0x30, 0x02, 0x32, 0x01, 0x03]).unwrap();
    assert_eq!(decoded.values, [1, 2, 3]);
}

#[test]
fn proto3_defaults_are_omitted() {
    assert_eq!(base(PingReq::default()), []);
    let zeroes = PingReq {
        text: String::new(),
        enter_type: EnterType::NONE,
        ..PingReq::default()
    };
    assert_eq!(encode(Version::V99, zeroes).1, []);
}

#[test]
fn proto3_optional_zero_is_written() {
    let ping = PingReq { maybe: Some(0), ..PingReq::default() };
    assert_eq!(base(ping.clone()), [0x20, 0x00]);
    assert_eq!(encode(Version::V99, ping.clone()).1, [0x60, 0x00]);
    assert_eq!(PingReq::decode(&[0x20, 0x00]), Ok(ping));
}

#[test]
fn oneof_member_at_its_default_is_written() {
    let entity = SceneEntityInfo {
        entity: Some(Entity::MonsterId(0)),
        ..SceneEntityInfo::default()
    };
    assert_eq!(entity.encode_to_vec(), [0x30, 0x00]);
}

#[test]
fn oneof_last_occurrence_wins_on_decode() {
    let bytes = [0x2a, 0x02, 0x08, 0x07, 0x30, 0x05];
    assert_eq!(
        SceneEntityInfo::decode(&bytes).unwrap().entity,
        Some(Entity::MonsterId(5))
    );
    let bytes = [0x30, 0x05, 0x2a, 0x02, 0x08, 0x07];
    let avatar = AvatarInfo { guid: 7, ..AvatarInfo::default() };
    assert_eq!(
        SceneEntityInfo::decode(&bytes).unwrap().entity,
        Some(Entity::Avatar(avatar))
    );
}

#[test]
fn map_entries_encode_in_key_order() {
    let ping = PingReq {
        names: BTreeMap::from([(2, "b".to_owned()), (1, "a".to_owned())]),
        ..PingReq::default()
    };

    let entry = |key: u8, value: u8| [0x2a, 0x05, 0x08, key, 0x12, 0x01, value];
    assert_eq!(
        base(ping.clone()),
        [entry(1, b'a'), entry(2, b'b')].concat()
    );
    let reversed = [entry(2, b'b'), entry(1, b'a')].concat();
    assert_eq!(PingReq::decode(&reversed), Ok(ping));
}

#[test]
fn version_only_fields_land_in_unknown_fields() {
    let packet = Version::V99
        .decode(CmdId(101), &[0x20, 0x01, 0x78, 0x2a])
        .unwrap();
    let Packet::PingReq(ping) = packet else {
        panic!("decoded as {packet:?}");
    };

    assert_eq!(ping.seq, 1);
    let unknown: Vec<_> = ping.unknown_fields.iter().collect();
    assert_eq!(unknown.len(), 1);
    assert_eq!(unknown[0].field, 15);
    assert_eq!(unknown[0].value, UnknownValue::Varint(42));
}

#[test]
fn unknown_fields_cross_base_back_to_the_version_that_numbered_them_only() {
    let bytes = [0x20, 0x01, 0x78, 0x2a];
    let packet = Version::V99.decode(CmdId(101), &bytes).unwrap();
    let tunnel = base(packet.clone());
    // `CARRIER_FIELD` as a length-delimited tag, then origin 99 and field 15.
    let carried = [0xf2, 0xff, 0xff, 0xff, 0x0f, 0x03, 99, 0x78, 0x2a];
    assert_eq!(tunnel, [&[0x10, 0x01][..], &carried].concat());

    let back = Packet::decode_base(MessageKind::PingReq, &tunnel).unwrap();
    assert_eq!(back, packet);
    assert_eq!(encode(Version::V99, back.clone()).1, bytes);
    assert_eq!(encode(Version::V98, back).1, [0x40, 0x01]);
}

#[test]
fn shared_message_re_emits_unknown_fields() {
    let vector = Vector::decode(&[0x0d, 0, 0, 0x80, 0x3f, 0x78, 0x01]).unwrap();
    assert_eq!(vector.x, 1.0);
    assert_eq!(vector.encode_to_vec(), [0x0d, 0, 0, 0x80, 0x3f, 0x78, 0x01]);
}

#[test]
fn masked_field_is_written_even_when_its_real_value_is_zero() {
    let (cmd_id, bytes) = encode(Version::V98, EnterSceneDoneRsp::default());
    assert_eq!(cmd_id, CmdId(204));
    let retcode = 27936i32.wrapping_sub(48812);
    assert_eq!(retcode, -20876);
    let mut expected = vec![0x58];
    open_shen_protobuf::encode::put_varint(&mut expected, retcode as i64 as u64);
    let token = 49009u32.wrapping_sub(34315);
    expected.push(0x60);
    open_shen_protobuf::encode::put_varint(&mut expected, u64::from(token));
    expected.extend_from_slice(&[0x68, 0x05]);
    assert_eq!(bytes, expected);
    assert_eq!(encode(Version::V99, EnterSceneDoneRsp::default()).1, []);
}

#[test]
fn absent_masked_field_decodes_to_the_inverse_of_zero() {
    let packet = Version::V98.decode(CmdId(204), &[]).unwrap();
    let Packet::EnterSceneDoneRsp(rsp) = packet else {
        panic!("decoded as {packet:?}");
    };

    assert_eq!(rsp.retcode, 0i32.wrapping_add(48812) ^ 27936);
    assert_eq!(rsp.enter_scene_token, 34315 ^ 49009);
    assert_eq!(rsp.host_entity_id, 5);
    let (_, bytes) = encode(
        Version::V98,
        EnterSceneDoneRsp { retcode: 1000, ..EnterSceneDoneRsp::default() },
    );
    let packet = Version::V98.decode(CmdId(204), &bytes).unwrap();
    let Packet::EnterSceneDoneRsp(rsp) = packet else {
        panic!("decoded as {packet:?}");
    };

    assert_eq!(rsp.retcode, 1000);
    assert_eq!(rsp.host_entity_id, 0);
}

#[test]
fn absent_masked_entity_id_that_unmasks_to_an_invalid_id_fails_the_decode() {
    let empty_owner = [0x0a, 0x00];
    let result = Version::V98.decode(CmdId(207), &empty_owner);
    assert!(
        matches!(
            result,
            Err(ProtoError::Decode {
                kind: MessageKind::MiscNotify,
                source: DecodeError::InvalidEntityId { field: 2 }
            })
        ),
        "{result:?}"
    );
    let mut dynamic = open_shen_protobuf::reflect::DynamicMessage::default();
    let numbering = open_shen_protobuf::reflect::Numbering {
        set: &open_shen_protobuf_fixtures_v98::DESCRIPTORS,
        entity_id_shift: Some(21),
        origin: 98,
    };

    let reflective = open_shen_protobuf::reflect::merge_dynamic(
        &numbering,
        EntityOwner::descriptor().1,
        &mut dynamic,
        &mut open_shen_protobuf::Reader::new(&[]),
    );
    assert_eq!(reflective, Err(DecodeError::InvalidEntityId { field: 2 }));
    let owner = MiscNotify {
        owner: Some(EntityOwner { owner_id: AVATAR_ONE, ..EntityOwner::default() }),
        ..MiscNotify::default()
    };

    let (cmd_id, bytes) = encode(Version::V98, owner.clone());
    assert_eq!(Version::V98.decode(cmd_id, &bytes).unwrap(), owner.into());
}

#[test]
fn fixed_width_repeats_and_oneof_enums_round_trip_in_every_numbering() {
    let misc = MiscNotify {
        weights: vec![1.5, -0.0],
        ratios: vec![0.25],
        stamp: 7,
        pick: Some(Pick::Kind(EnterType::SELF)),
        ..MiscNotify::default()
    };

    let weights = [
        &[0x0a, 0x10][..],
        &1.5f64.to_le_bytes(),
        &(-0.0f64).to_le_bytes(),
    ]
    .concat();
    let ratios = [&[0x12, 0x04][..], &0.25f32.to_le_bytes()].concat();
    let stamp = [&[0x1d][..], &7u32.to_le_bytes()].concat();
    assert_eq!(
        base(misc.clone()),
        [weights, ratios, stamp, vec![0x20, 0x01]].concat()
    );
    for version in Version::ALL {
        let (cmd_id, bytes) = encode(*version, misc.clone());
        assert_eq!(
            version.decode(cmd_id, &bytes).unwrap(),
            misc.clone().into(),
            "{version:?}"
        );
    }

    let angle = MiscNotify {
        pick: Some(Pick::Angle(0.0)),
        ..MiscNotify::default()
    };

    assert_eq!(base(angle), [0x2d, 0, 0, 0, 0]);
}

#[test]
fn entity_id_is_shifted_per_version_and_neutral_in_base() {
    let entity = SceneEntityInfo {
        entity_id: AVATAR_ONE,
        ..SceneEntityInfo::default()
    };

    let mut v99 = vec![0x18];
    open_shen_protobuf::encode::put_varint(&mut v99, 0x0800_0001);
    let mut v98 = vec![0x48];
    open_shen_protobuf::encode::put_varint(&mut v98, 0x0020_0001);
    let mut neutral = vec![0x08];
    open_shen_protobuf::encode::put_varint(&mut neutral, 0x0800_0001);
    assert_eq!(
        entity_body(&encode(Version::V99, appear(entity.clone())).1),
        v99
    );
    assert_eq!(
        entity_body(&encode(Version::V98, appear(entity.clone())).1),
        v98
    );
    assert_eq!(entity_body(&base(appear(entity.clone()))), neutral);
    let (cmd_id, bytes) = encode(Version::V98, appear(entity.clone()));
    assert_eq!(
        Version::V98.decode(cmd_id, &bytes).unwrap(),
        appear(entity).into()
    );
}

#[test]
fn masked_entity_id_is_shifted_before_masking() {
    let rsp = EnterSceneDoneRsp {
        host_entity_id: AVATAR_ONE,
        ..EnterSceneDoneRsp::default()
    };

    let (cmd_id, bytes) = encode(Version::V98, rsp.clone());
    let mut expected = vec![0x68];
    open_shen_protobuf::encode::put_varint(&mut expected, u64::from(0x0020_0001u32 ^ 5));
    assert!(bytes.ends_with(&expected), "{bytes:02x?}");
    assert_eq!(Version::V98.decode(cmd_id, &bytes).unwrap(), rsp.into());
}

#[test]
fn entity_ids_in_repeated_fields_and_map_keys_are_shifted() {
    let entity = SceneEntityInfo {
        guest_ids: vec![AVATAR_ONE, 0],
        owners: BTreeMap::from([(AVATAR_ONE, 3)]),
        ..SceneEntityInfo::default()
    };

    let (cmd_id, bytes) = encode(Version::V98, appear(entity.clone()));
    let body = entity_body(&bytes);
    let mut guests = vec![0x22, 0x05];
    open_shen_protobuf::encode::put_varint(&mut guests, 0x0020_0001);
    guests.push(0x00);
    let mut owner = vec![0x1a, 0x07, 0x08];
    open_shen_protobuf::encode::put_varint(&mut owner, 0x0020_0001);
    owner.extend_from_slice(&[0x10, 0x03]);
    assert_eq!(body, [guests, owner].concat());
    assert_eq!(
        Version::V98.decode(cmd_id, &bytes).unwrap(),
        appear(entity).into()
    );
}

#[test]
fn wire_entity_id_with_a_category_above_31_fails_the_decode() {
    let mut inner = vec![0x48];
    open_shen_protobuf::encode::put_varint(&mut inner, 32 << 21);
    let mut body = vec![0x1a, inner.len() as u8];
    body.extend_from_slice(&inner);
    let result = Version::V98.decode(CmdId(203), &body);
    assert!(matches!(
        result,
        Err(ProtoError::Decode {
            kind: MessageKind::SceneEntityAppearNotify,
            source: DecodeError::InvalidEntityId { field: 9 }
        })
    ));
}

#[test]
fn entity_id_too_wide_for_the_receiver_is_left_out_and_counted() {
    let too_wide = 1 << 27 | 1 << 21;
    let entity = SceneEntityInfo {
        entity_id: too_wide,
        guest_ids: vec![too_wide, AVATAR_ONE],
        owners: BTreeMap::from([(too_wide, 1)]),
        ..SceneEntityInfo::default()
    };

    let before = Version::V98.encode_drops().entity_ids;
    let (_, bytes) = encode(Version::V98, appear(entity.clone()));
    assert_eq!(Version::V98.encode_drops().entity_ids - before, 3);
    let mut guests = vec![0x22, 0x04];
    open_shen_protobuf::encode::put_varint(&mut guests, 0x0020_0001);
    assert_eq!(entity_body(&bytes), guests);
    let (_, wide) = encode(Version::V99, appear(entity));
    assert!(entity_body(&wide).len() > guests.len());
    assert_eq!(Version::V99.encode_drops().entity_ids, 0);
}

#[test]
fn shared_message_uses_one_numbering_in_every_version() {
    let entity = SceneEntityInfo {
        pos: Some(Vector { x: 1.0, ..Vector::default() }),
        ..SceneEntityInfo::default()
    };
    let vector = [0x0d, 0, 0, 0x80, 0x3f];
    assert_eq!(
        entity_body(&encode(Version::V99, appear(entity.clone())).1),
        [&[0x0a, 0x05][..], &vector].concat()
    );
    assert_eq!(
        entity_body(&encode(Version::V98, appear(entity)).1),
        [&[0x12, 0x05][..], &vector].concat()
    );
}

#[test]
fn recursive_message_round_trips() {
    let leaf = |value| TreeNode { value, ..TreeNode::default() };
    let tree = TreeNotify {
        root: Some(TreeNode {
            value: 1,
            left: Some(Box::new(TreeNode {
                left: Some(Box::new(leaf(3))),
                ..leaf(2)
            })),
            children: vec![leaf(4), leaf(5)],
            ..TreeNode::default()
        }),
        ..TreeNotify::default()
    };

    for version in Version::ALL {
        let (cmd_id, bytes) = encode(*version, tree.clone());
        assert_eq!(version.decode(cmd_id, &bytes).unwrap(), tree.clone().into());
    }

    assert_eq!(TreeNotify::decode(&tree.encode_to_vec()), Ok(tree));
}

#[test]
fn command_missing_in_a_version_returns_not_in_version() {
    let mut out = Vec::new();
    let result = Version::V98.encode(&OnlyInV99Req::default().into(), &mut out);
    assert!(matches!(
        result,
        Err(ProtoError::NotInVersion { version: "v98", message: "OnlyInV99Req" })
    ));
    assert_eq!(Version::V98.cmd_id(MessageKind::OnlyInV99Req), None);
    assert_eq!(
        Version::V99.cmd_id(MessageKind::OnlyInV99Req),
        Some(CmdId(106))
    );
}

#[test]
fn unknown_cmd_id_returns_unknown_cmd_id() {
    assert!(matches!(
        Version::V99.decode(CmdId(9999), &[]),
        Err(ProtoError::UnknownCmdId { version: "v99", cmd_id: CmdId(9999) })
    ));
    assert_eq!(Version::V99.kind(CmdId(9999)), None);
}

#[test]
fn every_kind_decodes_from_an_empty_body_in_every_version() {
    for version in Version::ALL {
        for kind in MessageKind::ALL {
            let Some(cmd_id) = version.cmd_id(*kind) else {
                continue;
            };

            assert_eq!(version.kind(cmd_id), Some(*kind));
            let packet = version.decode(cmd_id, &[]).expect("empty body decodes");
            assert_eq!(packet.kind(), *kind);
        }
    }
}

#[test]
fn message_kind_values_are_the_declared_command_ids() {
    let declared = [
        (MessageKind::PingReq, 1),
        (MessageKind::PingRsp, 2),
        (MessageKind::SceneEntityAppearNotify, 3),
        (MessageKind::EnterSceneDoneRsp, 4),
        (MessageKind::TreeNotify, 5),
        (MessageKind::OnlyInV99Req, 6),
        (MessageKind::MiscNotify, 7),
        (MessageKind::CombatInvocationsNotify, 8),
    ];
    for (kind, id) in declared {
        assert_eq!(kind.to_u16(), id);
        assert_eq!(MessageKind::from_u16(id), Some(kind));
    }

    assert_eq!(MessageKind::ALL.len(), declared.len());
    assert_eq!(MessageKind::from_u16(9), None);
    assert_eq!(MessageKind::TreeNotify.name(), "TreeNotify");
}

#[test]
fn first_packet_candidates_lists_every_version_sharing_a_cmd_id() {
    assert_eq!(
        Version::first_packet_candidates(CmdId(101)),
        [Version::V98, Version::V99]
    );
    assert_eq!(Version::first_packet_candidates(CmdId(106)), [Version::V99]);
    assert_eq!(Version::first_packet_candidates(CmdId(102)), []);
}

#[test]
fn client_version_string_selects_by_major_and_minor() {
    assert_eq!(
        Version::from_client_version("OSRELWin9.8.0"),
        Some(Version::V98)
    );
    assert_eq!(
        Version::from_client_version("CNRELAndroid9.9.51"),
        Some(Version::V99)
    );
    assert_eq!(Version::from_client_version("9.9"), Some(Version::V99));
    assert_eq!(Version::from_client_version("OSRELWin9.7.0"), None);
    assert_eq!(Version::from_client_version("OSRELWin"), None);
    assert_eq!(Version::from_name("v98"), Some(Version::V98));
    assert_eq!(Version::V99.name(), "v99");
    assert_eq!(Version::V98.origin(), 98);
}

#[test]
fn try_from_packet_returns_the_command_or_the_original_packet() {
    let packet: Packet = ping_seq(3).into();
    assert_eq!(PingReq::try_from(packet.clone()), Ok(ping_seq(3)));
    assert_eq!(PingRsp::try_from(packet.clone()), Err(packet));
}

#[test]
fn unknown_field_numbers_lists_version_only_fields() {
    let body = [0x78, 0x01, 0x20, 0x01, 0x78, 0x02, 0x80, 0x01, 0x00];
    let packet = Version::V99.decode(CmdId(101), &body).unwrap();
    assert_eq!(packet.unknown_field_numbers(), [15, 16]);
    assert_eq!(
        Packet::from(ping_seq(1)).unknown_field_numbers(),
        Vec::<u32>::new()
    );
}

#[test]
fn open_enum_name_is_the_prefix_stripped_constant_name() {
    assert_eq!(EnterType::SELF, EnterType(1));
    assert_eq!(EnterType::SELF.name(), Some("SELF"));
    assert_eq!(EnterType::ENTER_TYPE_2D.name(), Some("ENTER_TYPE_2D"));
    assert_eq!(EnterType(9).name(), None);
    assert_eq!(
        format!("{:?} {:?}", EnterType::NONE, EnterType(9)),
        "NONE 9"
    );
    let ping = PingReq { enter_type: EnterType(9), ..PingReq::default() };
    assert_eq!(PingReq::decode(&ping.encode_to_vec()), Ok(ping));
}

#[test]
fn open_enum_lists_its_values_and_finds_them_by_any_name() {
    assert_eq!(
        EnterType::all(),
        [EnterType::NONE, EnterType::SELF, EnterType::ENTER_TYPE_2D]
    );
    assert_eq!(EnterType::from_name("SELF"), Some(EnterType::SELF));
    assert_eq!(
        EnterType::from_name("enter_type_self"),
        Some(EnterType::SELF)
    );
    assert_eq!(EnterType::from_name("Self"), Some(EnterType::SELF));
    assert_eq!(EnterType::from_name("2d"), Some(EnterType::ENTER_TYPE_2D));
    assert_eq!(
        EnterType::from_name("ENTER_TYPE_2D"),
        Some(EnterType::ENTER_TYPE_2D)
    );
    assert_eq!(EnterType::from_name("TYPE_SELF"), None);
    assert_eq!(EnterType::from_name("SEL"), None);
    assert_eq!(EnterType::from_name(""), None);
}

#[test]
fn open_enum_short_name_drops_the_shared_prefix() {
    assert_eq!(EnterType::SELF.short_name(), Some("SELF"));
    assert_eq!(EnterType::ENTER_TYPE_2D.short_name(), Some("2D"));
    assert_eq!(EnterType(7).short_name(), None);
}

#[test]
fn standalone_message_encodes_with_each_versions_numbers() {
    let rsp = QueryRegionRsp {
        retcode: 1,
        region: "a".to_owned(),
        ..QueryRegionRsp::default()
    };

    let mut v99 = Vec::new();
    Version::V99
        .encode_standalone(StandaloneRef::QueryRegionRsp(&rsp), &mut v99)
        .unwrap();
    assert_eq!(v99, [0x38, 0x01, 0x42, 0x01, b'a']);
    let mut v98 = Vec::new();
    Version::V98
        .encode_standalone(StandaloneRef::QueryRegionRsp(&rsp), &mut v98)
        .unwrap();
    assert_eq!(v98, [0x10, 0x01, 0x0a, 0x01, b'a']);
}

#[test]
fn nested_types_live_in_their_parents_module() {
    let entity = SceneEntityInfo {
        motion: Some(Motion { speed: 2.0, ..Motion::default() }),
        ..SceneEntityInfo::default()
    };
    assert_eq!(entity.encode_to_vec(), [0x3a, 0x05, 0x0d, 0, 0, 0, 0x40]);
}

#[test]
fn client_codes_are_listed_per_manifest_version() {
    let codes = client_codes("v98");
    assert_eq!(codes.len(), 1);
    assert_eq!(
        (codes[0].family, codes[0].name, codes[0].code),
        ("gacha_type", "FIXTURE_GACHA", 301)
    );
    assert!(client_codes("v99").is_empty());
    assert!(client_codes("v1").is_empty());
    assert_eq!(open_shen_protobuf_fixtures::ENTITY_MAX_INDEX, (1 << 21) - 1);
    assert_eq!(open_shen_protobuf_fixtures::ENTITY_CLIENT_MARK, 0);
    assert_eq!(
        open_shen_protobuf_fixtures::client_entity_mark("v98"),
        Some(0)
    );
    assert_eq!(open_shen_protobuf_fixtures::client_entity_mark("v1"), None);
}

#[test]
fn packet_to_json_names_fields_and_lists_unknown_ones() {
    let packet = Version::V99
        .decode(CmdId(101), &[0x20, 0x07, 0x78, 0x01])
        .unwrap();
    let json = packet.to_json();
    assert!(json.contains("\"seq\":7"), "{json}");
    let unknown = r#""_unknown":[{"field":15,"wire":"varint","data":"AQ=="}]"#;
    assert!(json.contains(unknown), "{json}");
}
