use std::collections::BTreeMap;

use open_shen_protobuf::reflect::{DynamicMessage, Numbering, encode_dynamic, merge_dynamic};
use open_shen_protobuf::{Message, Reader};
use open_shen_protobuf_fixtures::game::combat_invoke_entry::CombatData;
use open_shen_protobuf_fixtures::game::misc_notify::Pick;
use open_shen_protobuf_fixtures::game::scene_entity_info::{Entity, Motion};
use open_shen_protobuf_fixtures::game::{
    AvatarInfo, CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, EnterSceneDoneRsp,
    EnterType, EntityMoveInfo, EntityOwner, EvtBeingHitInfo, MiscNotify, OnlyInV99Req, PingReq,
    PingRsp, QueryRegionRsp, SceneEntityAppearNotify, SceneEntityInfo, TreeNode, TreeNotify,
    Vector,
};
use open_shen_protobuf_fixtures::{
    Command, DESCRIPTORS, MessageKind, Packet, StandaloneRef, Version,
};

/// `(Avatar, 1)` in the neutral layout.
const AVATAR_ONE: u32 = 0x0800_0001;

fn numbering(version: Version) -> Numbering<'static> {
    let (set, shift) = match version {
        Version::V98 => (&open_shen_protobuf_fixtures_v98::DESCRIPTORS, 21),
        Version::V99 => (&open_shen_protobuf_fixtures_v99::DESCRIPTORS, 27),
    };
    Numbering {
        set,
        entity_id_shift: Some(shift),
        origin: version.origin(),
    }
}

fn reflective(numbering: &Numbering<'_>, message: &impl Message) -> Vec<u8> {
    let mut out = Vec::new();
    let index = descriptor_index(message);
    encode_dynamic(numbering, index, &message.to_dynamic(), &mut out);
    out
}

fn descriptor_index<T: Message>(_: &T) -> u32 {
    T::descriptor().1
}

fn assert_base_agrees<T: Message + PartialEq + std::fmt::Debug>(message: &T) {
    let base = Numbering {
        set: &DESCRIPTORS,
        entity_id_shift: None,
        origin: 0,
    };
    assert_eq!(
        reflective(&base, message),
        message.encode_to_vec(),
        "base {message:?}"
    );
    assert_eq!(&T::from_dynamic(message.to_dynamic()), message);
}

fn assert_paths_agree<T: Command + Clone + PartialEq + std::fmt::Debug>(message: T) {
    assert_base_agrees(&message);
    let packet: Packet = message.clone().into();
    for version in Version::ALL {
        let mut compiled = Vec::new();
        if version.encode(&packet, &mut compiled).is_err() {
            continue;
        }
        let dynamic = reflective(&numbering(*version), &message);
        assert_eq!(dynamic, compiled, "{version:?} {message:?}");
    }
}

#[test]
fn reflective_encode_matches_the_compiled_codec_for_every_fixture_message() {
    assert_paths_agree(PingReq {
        client_time: 7,
        seq: 150,
        text: "hi".to_owned(),
        maybe: Some(0),
        names: BTreeMap::from([(2, "b".to_owned()), (1, String::new())]),
        values: vec![1, 300, 0],
        enter_type: EnterType::SELF,
        ..PingReq::default()
    });
    assert_paths_agree(PingReq::default());
    assert_paths_agree(PingRsp {
        retcode: -1,
        client_time: 2,
        ..PingRsp::default()
    });
    let entity = SceneEntityInfo {
        entity_id: 0x0800_0001,
        pos: Some(Vector {
            x: 1.0,
            y: -0.0,
            z: 3.5,
            ..Vector::default()
        }),
        guest_ids: vec![0x0800_0002, 0],
        owners: BTreeMap::from([(0x0800_0003, 4), (0, 0)]),
        entity: Some(Entity::Avatar(AvatarInfo {
            guid: u64::MAX,
            name: "a".to_owned(),
            ..AvatarInfo::default()
        })),
        motion: Some(Motion {
            speed: 2.0,
            ..Motion::default()
        }),
        ..SceneEntityInfo::default()
    };
    let monster = SceneEntityInfo {
        entity: Some(Entity::MonsterId(0)),
        ..SceneEntityInfo::default()
    };
    assert_paths_agree(SceneEntityAppearNotify {
        entity_list: vec![entity, monster, SceneEntityInfo::default()],
        appear_type: 3,
        ..SceneEntityAppearNotify::default()
    });
    assert_paths_agree(EnterSceneDoneRsp::default());
    assert_paths_agree(EnterSceneDoneRsp {
        retcode: -5,
        enter_scene_token: 1000,
        host_entity_id: 0x0800_0001,
        ..EnterSceneDoneRsp::default()
    });
    let leaf = TreeNode {
        value: 9,
        ..TreeNode::default()
    };
    assert_paths_agree(TreeNotify {
        root: Some(TreeNode {
            value: 1,
            left: Some(Box::new(leaf.clone())),
            children: vec![leaf.clone(), TreeNode::default()],
            ..TreeNode::default()
        }),
        ..TreeNotify::default()
    });
    assert_paths_agree(MiscNotify {
        weights: vec![1.5, -0.0],
        ratios: vec![0.25, 0.0],
        stamp: 0,
        pick: Some(Pick::Kind(EnterType::SELF)),
        owner: Some(EntityOwner {
            owner_id: AVATAR_ONE,
            ..EntityOwner::default()
        }),
        ..MiscNotify::default()
    });
    assert_paths_agree(MiscNotify {
        pick: Some(Pick::Angle(0.0)),
        stamp: 9,
        ..MiscNotify::default()
    });
    let too_wide = SceneEntityInfo {
        entity_id: 1 << 27 | 1 << 21,
        guest_ids: vec![1 << 21, AVATAR_ONE],
        owners: BTreeMap::from([(1 << 21, 2), (AVATAR_ONE, 3)]),
        ..SceneEntityInfo::default()
    };
    assert_paths_agree(SceneEntityAppearNotify {
        entity_list: vec![too_wide],
        ..SceneEntityAppearNotify::default()
    });
    assert_paths_agree(OnlyInV99Req {
        a: 4,
        ..OnlyInV99Req::default()
    });
}

fn entry(combat_data: CombatData) -> CombatInvokeEntry {
    CombatInvokeEntry {
        combat_data,
        forward_type: 2,
        ..CombatInvokeEntry::default()
    }
}

fn raw(origin: u16, bytes: &[u8]) -> CombatInvokeEntry {
    entry(CombatData::Raw {
        argument: CombatTypeArgument::FACE_TO_DIR,
        origin,
        bytes: bytes.to_vec(),
    })
}

#[test]
fn reflective_encode_matches_the_compiled_codec_for_payloads() {
    let hit = entry(CombatData::EvtBeingHit(EvtBeingHitInfo {
        attacker_id: AVATAR_ONE,
        damage: 3.5,
        ..EvtBeingHitInfo::default()
    }));
    let moved = entry(CombatData::EntityMove(EntityMoveInfo {
        scene_time: 9,
        ..EntityMoveInfo::default()
    }));
    let set_pos = entry(CombatData::SetPos(Vector {
        y: 2.0,
        ..Vector::default()
    }));
    assert_paths_agree(CombatInvocationsNotify {
        invoke_list: vec![
            hit.clone(),
            raw(98, &[1]),
            raw(99, &[2]),
            raw(0, &[]),
            moved,
            set_pos,
            CombatInvokeEntry::default(),
        ],
        last: Some(raw(98, &[3])),
        by_id: BTreeMap::from([(1, raw(99, &[4])), (2, hit)]),
        ..CombatInvocationsNotify::default()
    });
    assert_paths_agree(CombatInvocationsNotify {
        last: Some(raw(99, &[5])),
        ..CombatInvocationsNotify::default()
    });
}

#[test]
fn reflective_encode_matches_the_compiled_codec_for_non_command_messages() {
    let region = QueryRegionRsp {
        retcode: 3,
        region: "r".to_owned(),
        ..QueryRegionRsp::default()
    };
    assert_base_agrees(&region);
    for version in Version::ALL {
        let mut compiled = Vec::new();
        version
            .encode_standalone(StandaloneRef::QueryRegionRsp(&region), &mut compiled)
            .expect("both versions pair it");
        assert_eq!(
            reflective(&numbering(*version), &region),
            compiled,
            "{version:?}"
        );
    }
    let vector = Vector {
        x: 1.0,
        z: -2.0,
        ..Vector::default()
    };
    let motion = Motion {
        speed: 4.0,
        ..Motion::default()
    };
    let owner = EntityOwner {
        owner_id: AVATAR_ONE,
        ..EntityOwner::default()
    };
    assert_base_agrees(&vector);
    assert_base_agrees(&motion);
    assert_base_agrees(&owner);
    let mut compiled = Vec::new();
    open_shen_protobuf_fixtures_v98::__codec::encode_scene_entity_info__motion(
        &motion,
        &mut compiled,
    );
    assert_eq!(reflective(&numbering(Version::V98), &motion), compiled);
    let mut compiled = Vec::new();
    open_shen_protobuf_fixtures_v98::__codec::encode_entity_owner(&owner, &mut compiled);
    assert_eq!(reflective(&numbering(Version::V98), &owner), compiled);
    for version in Version::ALL {
        assert_eq!(
            reflective(&numbering(*version), &vector),
            vector.encode_to_vec(),
            "{version:?}"
        );
    }
}

#[test]
fn shared_message_unknown_fields_cross_the_reflective_base_path_raw() {
    // Vector: x 1.0, unknown 9 = 7. v99 numbers `pos` 1 and `entity_list` 2, base 2 and 1.
    let vector = [0x0d, 0, 0, 0x80, 0x3f, 0x48, 0x07];
    let v99 = [&[0x12, 9, 0x0a, 7][..], &vector].concat();
    let base = [&[0x0a, 9, 0x12, 7][..], &vector].concat();
    let index = SceneEntityAppearNotify::descriptor().1;

    let mut dynamic = DynamicMessage::default();
    merge_dynamic(
        &numbering(Version::V99),
        index,
        &mut dynamic,
        &mut Reader::new(&v99),
    )
    .expect("decodes");
    let base_numbering = Numbering {
        set: &DESCRIPTORS,
        entity_id_shift: None,
        origin: 0,
    };
    let mut tunnel = Vec::new();
    encode_dynamic(&base_numbering, index, &dynamic, &mut tunnel);
    assert_eq!(tunnel, base);

    let packet = Packet::decode_base(MessageKind::SceneEntityAppearNotify, &tunnel).unwrap();
    let mut compiled = Vec::new();
    Version::V99.encode(&packet, &mut compiled).unwrap();
    assert_eq!(compiled, v99);
    let notify = SceneEntityAppearNotify::try_from(packet).unwrap();
    assert_eq!(reflective(&numbering(Version::V99), &notify), v99);
}
