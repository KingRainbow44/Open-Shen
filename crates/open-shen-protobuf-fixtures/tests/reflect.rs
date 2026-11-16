use std::collections::BTreeMap;

use open_shen_protobuf::Message;
use open_shen_protobuf::reflect::{Numbering, encode_dynamic};
use open_shen_protobuf_fixtures::game::scene_entity_info::{Entity, Motion};
use open_shen_protobuf_fixtures::game::{
    AvatarInfo, EnterSceneDoneRsp, EnterType, OnlyInV99Req, PingReq, PingRsp,
    SceneEntityAppearNotify, SceneEntityInfo, TreeNode, TreeNotify, Vector,
};
use open_shen_protobuf_fixtures::{Command, DESCRIPTORS, Packet, Version};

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

fn assert_paths_agree<T: Command + Clone + PartialEq + std::fmt::Debug>(message: T) {
    let base = Numbering {
        set: &DESCRIPTORS,
        entity_id_shift: None,
        origin: 0,
    };
    assert_eq!(
        reflective(&base, &message),
        message.encode_to_vec(),
        "base {message:?}"
    );
    assert_eq!(T::from_dynamic(message.to_dynamic()), message);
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
    assert_paths_agree(OnlyInV99Req {
        a: 4,
        ..OnlyInV99Req::default()
    });
}
