use std::sync::{Mutex, MutexGuard, PoisonError};

use open_shen_protobuf::reflect::{FieldRemap, RemapError};
use open_shen_protobuf::{CmdId, DecodeError, Reader};
use open_shen_protobuf_fixtures::game::combat_invoke_entry::CombatData;
use open_shen_protobuf_fixtures::game::{
    CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, EmptyInfo, PingReq, PingRsp,
    SceneEntityAppearNotify, SceneEntityInfo,
};
use open_shen_protobuf_fixtures::{Packet, Version};
use open_shen_protobuf_fixtures_v99::__codec;

/// Remaps are process-wide per version, so these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    let guard = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    Version::V99.clear_remaps();
    guard
}

fn encode(packet: impl Into<Packet>) -> Vec<u8> {
    let mut out = Vec::new();
    Version::V99
        .encode(&packet.into(), &mut out)
        .expect("encodes");
    out
}

fn ping(seq: u32) -> PingReq {
    PingReq {
        seq,
        ..PingReq::default()
    }
}

const SEQ_TO_20: FieldRemap<'static> = FieldRemap {
    message: "PingReq",
    field: "seq",
    number: 20,
};

#[test]
fn remapped_field_is_written_and_read_at_its_new_number() {
    let _turn = turn();
    Version::V99.remap(&[SEQ_TO_20]).unwrap();
    assert_eq!(encode(ping(150)), [0xa0, 0x01, 0x96, 0x01]);
    let decoded = Version::V99
        .decode(CmdId(101), &[0xa0, 0x01, 0x96, 0x01])
        .unwrap();
    assert_eq!(decoded, ping(150).into());
    let old_number = Version::V99
        .decode(CmdId(101), &[0x20, 0x96, 0x01])
        .unwrap();
    assert_eq!(old_number.unknown_field_numbers(), [4]);
    Version::V99.clear_remaps();
}

#[test]
fn failed_remapped_decode_returns_the_error_and_leaves_the_message() {
    let _turn = turn();
    Version::V99.remap(&[SEQ_TO_20]).unwrap();
    let mut m = ping(7);
    let result = __codec::merge_ping_req(&mut m, &mut Reader::new(&[0xa0, 0x01, 0x96, 0x01, 0xa0]));
    Version::V99.clear_remaps();
    assert!(
        matches!(result, Err(DecodeError::Truncated { .. })),
        "{result:?}"
    );
    assert_eq!(m, ping(7));
}

#[test]
fn field_less_message_stays_compiled_and_empty_under_a_remap() {
    let _turn = turn();
    Version::V99.remap(&[SEQ_TO_20]).unwrap();
    let mut out = Vec::new();
    __codec::encode_empty_info(&EmptyInfo::default(), &mut out);
    let len = __codec::len_empty_info(&EmptyInfo::default());
    let refused = Version::V99.remap(&[FieldRemap {
        message: "EmptyInfo",
        ..SEQ_TO_20
    }]);
    Version::V99.clear_remaps();
    assert!(out.is_empty());
    assert_eq!(len, 0);
    assert_eq!(
        refused,
        Err(RemapError::UnknownField("EmptyInfo.seq".to_owned()))
    );
}

#[test]
fn remap_leaves_other_messages_on_the_compiled_path() {
    let _turn = turn();
    let rsp = PingRsp {
        retcode: 1,
        client_time: 2,
        ..PingRsp::default()
    };
    let before = encode(rsp.clone());
    Version::V99.remap(&[SEQ_TO_20]).unwrap();
    assert_eq!(encode(rsp), before);
    let mut v98 = Vec::new();
    Version::V98.encode(&ping(150).into(), &mut v98).unwrap();
    assert_eq!(v98, [0x40, 0x96, 0x01]);
    Version::V99.clear_remaps();
}

#[test]
fn clear_remaps_restores_the_compiled_numbers() {
    let _turn = turn();
    Version::V99.remap(&[SEQ_TO_20]).unwrap();
    Version::V99.clear_remaps();
    assert_eq!(encode(ping(150)), [0x20, 0x96, 0x01]);
}

#[test]
fn remap_to_a_number_already_used_in_the_message_is_refused() {
    let _turn = turn();
    let clash = FieldRemap {
        number: 9,
        ..SEQ_TO_20
    };
    assert_eq!(
        Version::V99.remap(&[clash]),
        Err(RemapError::DuplicateNumber {
            message: "PingReq".to_owned(),
            number: 9
        })
    );
    let unknown = FieldRemap {
        message: "Nope",
        ..SEQ_TO_20
    };
    assert_eq!(
        Version::V99.remap(&[unknown]),
        Err(RemapError::UnknownMessage("Nope".to_owned()))
    );
    assert_eq!(encode(ping(150)), [0x20, 0x96, 0x01]);
}

#[test]
fn remapped_encoder_counts_left_out_ids_and_raw_entries() {
    let _turn = turn();
    Version::V98.clear_remaps();
    let remaps = [
        FieldRemap {
            message: "SceneEntityInfo",
            field: "motion",
            number: 20,
        },
        FieldRemap {
            message: "CombatInvocationsNotify",
            field: "last",
            number: 20,
        },
    ];
    Version::V98.remap(&remaps).unwrap();
    let before = Version::V98.encode_drops();
    let too_wide = 1 << 27 | 1 << 21;
    let appear = SceneEntityAppearNotify {
        entity_list: vec![SceneEntityInfo {
            entity_id: too_wide,
            guest_ids: vec![too_wide],
            ..SceneEntityInfo::default()
        }],
        ..SceneEntityAppearNotify::default()
    };
    Version::V98
        .encode(&appear.into(), &mut Vec::new())
        .unwrap();
    let from_v99 = CombatInvokeEntry {
        combat_data: CombatData::Raw {
            argument: CombatTypeArgument::FACE_TO_DIR,
            origin: 99,
            bytes: vec![1],
        },
        ..CombatInvokeEntry::default()
    };
    let notify = CombatInvocationsNotify {
        invoke_list: vec![from_v99.clone()],
        last: Some(from_v99),
        ..CombatInvocationsNotify::default()
    };
    Version::V98
        .encode(&notify.into(), &mut Vec::new())
        .unwrap();
    let after = Version::V98.encode_drops();
    Version::V98.clear_remaps();
    assert_eq!(after.entity_ids - before.entity_ids, 2);
    assert_eq!(after.raw_entries - before.raw_entries, 2);
}
