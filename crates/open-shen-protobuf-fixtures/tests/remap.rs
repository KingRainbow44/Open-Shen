use std::sync::{Mutex, MutexGuard, PoisonError};

use open_shen_protobuf::CmdId;
use open_shen_protobuf::reflect::{FieldRemap, RemapError};
use open_shen_protobuf_fixtures::game::{PingReq, PingRsp};
use open_shen_protobuf_fixtures::{Packet, Version};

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
