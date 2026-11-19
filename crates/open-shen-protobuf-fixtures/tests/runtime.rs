#![cfg(feature = "runtime-schema")]

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use open_shen_protobuf::CmdId;
use open_shen_protobuf::reflect::DescriptorSet;
use open_shen_protobuf_compiler::DiagnosticKind;
use open_shen_protobuf_compiler::runtime::{CompiledVersion, LoadError, load_version_schema};
use open_shen_protobuf_fixtures::game::{EnterSceneDoneRsp, OnlyInV99Req, PingReq, PingRsp};
use open_shen_protobuf_fixtures::{
    DESCRIPTORS, MessageKind, Packet, ProtoError, SHARED_FILES, Version,
};

/// Installed schemas are process-wide per version, so these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

/// Clears both versions on drop, so a failed test leaves no schema behind for the others.
struct Turn {
    _turn: MutexGuard<'static, ()>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        Version::V98.clear_remaps();
        Version::V99.clear_remaps();
    }
}

fn turn() -> Turn {
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    Version::V98.clear_remaps();
    Version::V99.clear_remaps();
    Turn { _turn: turn }
}

fn proto_dir(version: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(version)
        .join("proto")
}

/// `version`'s proto directory copied under the test's temp dir, `cmd.proto` passed through `edit`.
fn edited_copy(version: &str, name: &str, edit: impl FnOnce(String) -> String) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir is writable");
    let text = fs::read_to_string(proto_dir(version).join("cmd.proto")).expect("fixture exists");
    fs::write(dir.join("cmd.proto"), edit(text)).expect("temp dir is writable");
    dir
}

/// The compiled set and first packets the facade's `load_schema` passes for `version`.
fn compiled(version: Version) -> (&'static DescriptorSet, Vec<(u16, u16)>) {
    let (set, first) = match version {
        Version::V98 => (
            &open_shen_protobuf_fixtures_v98::DESCRIPTORS,
            open_shen_protobuf_fixtures_v98::FIRST_PACKETS,
        ),
        Version::V99 => (
            &open_shen_protobuf_fixtures_v99::DESCRIPTORS,
            open_shen_protobuf_fixtures_v99::FIRST_PACKETS,
        ),
    };
    let first = first.iter().map(|&(kind, id)| (kind.to_u16(), id.0));
    (set, first.collect())
}

/// `set` with every number, mask and payload target cleared, so a load must supply them all.
fn zeroed(set: &DescriptorSet) -> DescriptorSet {
    let mut set = set.clone();
    for message in set.messages.to_mut() {
        for field in message.fields.to_mut() {
            field.number = 0;
            field.mask = None;
            if let Some(payload) = &mut field.payload {
                payload.messages = Cow::Borrowed(&[]);
            }
        }
    }
    set
}

fn message_index(kind: MessageKind) -> u32 {
    let index = DESCRIPTORS
        .messages
        .iter()
        .position(|message| message.command == Some(kind.to_u16()))
        .expect("every kind has a descriptor");
    index as u32
}

fn encode(version: Version, packet: impl Into<Packet>) -> (CmdId, Vec<u8>) {
    let mut out = Vec::new();
    let cmd_id = version.encode(&packet.into(), &mut out).expect("encodes");
    (cmd_id, out)
}

#[test]
fn runtime_loader_correlates_by_the_same_rules_as_the_build() {
    let _turn = turn();
    for version in [Version::V98, Version::V99] {
        let name = version.name();
        let (set, first_packets) = compiled(version);
        let blank = zeroed(set);
        let blank = CompiledVersion {
            name,
            set: &blank,
            first_packets: &first_packets,
        };
        let outcome = load_version_schema(&DESCRIPTORS, SHARED_FILES, &blank, &proto_dir(name))
            .expect("the fixture version loads");
        assert_eq!(outcome.schema.set, *set, "{name}");
        let mut cmd_ids: Vec<(u32, u16)> = MessageKind::ALL
            .iter()
            .filter_map(|&kind| Some((message_index(kind), version.cmd_id(kind)?.0)))
            .collect();
        cmd_ids.sort_unstable();
        assert_eq!(outcome.schema.cmd_ids, cmd_ids, "{name}");
    }
    let (set, first_packets) = compiled(Version::V98);
    let v98 = CompiledVersion {
        name: "v98",
        set,
        first_packets: &first_packets,
    };
    let v98 = load_version_schema(&DESCRIPTORS, SHARED_FILES, &v98, &proto_dir("v98")).unwrap();
    let kinds: Vec<DiagnosticKind> = v98.report.warnings.iter().map(|w| w.kind).collect();
    assert_eq!(
        kinds,
        [
            DiagnosticKind::FieldMissing,
            DiagnosticKind::PayloadTypeMissing,
            DiagnosticKind::CommandMissing
        ],
        "{:?}",
        v98.report.warnings
    );
}

#[test]
fn runtime_loader_refuses_a_schema_with_a_correlation_error() {
    let _turn = turn();
    let dir = edited_copy("v99", "refused", |text| {
        text.replace("uint32 seq = 4;", "string seq = 4;")
    });
    let Err(LoadError::Refused { errors }) = Version::V99.load_schema(&dir) else {
        panic!("a shape mismatch loads");
    };
    let kinds: Vec<DiagnosticKind> = errors.iter().map(|error| error.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::FieldShapeMismatch], "{errors:?}");
    let ping = PingReq {
        seq: 150,
        ..PingReq::default()
    };
    assert_eq!(
        encode(Version::V99, ping),
        (CmdId(101), vec![0x20, 0x96, 0x01])
    );
}

fn ping() -> PingReq {
    PingReq {
        seq: 150,
        ..PingReq::default()
    }
}

#[test]
fn runtime_loader_refuses_a_directory_with_no_proto_files() {
    let _turn = turn();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("empty");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir is writable");
    let Err(LoadError::Refused { errors }) = Version::V99.load_schema(&dir) else {
        panic!("an empty directory loads");
    };
    assert!(!errors.is_empty());
    assert_eq!(
        encode(Version::V99, ping()),
        (CmdId(101), vec![0x20, 0x96, 0x01])
    );
}

#[test]
fn runtime_loader_refuses_a_schema_that_leaves_a_first_packet_without_a_cmd_id() {
    let _turn = turn();
    let dir = edited_copy("v99", "no-first-packet", |text| {
        text.replace("  option (open_shen.cmd_id) = 101;\n", "")
            .replace("(open_shen.cmd_id) = 102;", "(open_shen.cmd_id) = 101;")
            .replace("uint32 seq = 4;", "uint32 seq = 20;")
    });
    let Err(LoadError::Refused { errors }) = Version::V99.load_schema(&dir) else {
        panic!("a schema giving PingReq's cmd id to PingRsp loads");
    };
    let kinds: Vec<DiagnosticKind> = errors.iter().map(|error| error.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::Manifest], "{errors:?}");
    assert_eq!(
        encode(Version::V99, ping()),
        (CmdId(101), vec![0x20, 0x96, 0x01])
    );
}

#[test]
fn installed_partial_directory_leaves_omitted_first_packets_on_their_compiled_cmd_ids() {
    let _turn = turn();
    let dir = edited_copy("v99", "partial", |text| {
        let header_end = text.find("enum EnterType").expect("fixture has it");
        let start = text
            .find("message EnterSceneDoneRsp")
            .expect("fixture has it");
        let end = start + text[start..].find("}\n").expect("message closes") + 2;
        format!("{}{}", &text[..header_end], &text[start..end])
    });
    Version::V99.load_schema(&dir).expect("loads");
    assert_eq!(
        encode(Version::V99, ping()),
        (CmdId(101), vec![0x20, 0x96, 0x01])
    );
    assert_eq!(
        Version::V99.kind(CmdId(106)),
        Some(MessageKind::OnlyInV99Req)
    );
    assert!(Version::first_packet_candidates(CmdId(101)).contains(&Version::V99));
}

#[test]
fn installed_schema_keeps_compiled_numbers_for_a_command_it_omits() {
    let _turn = turn();
    let dir = edited_copy("v99", "omitted", |text| {
        let start = text
            .find("message EnterSceneDoneRsp")
            .expect("fixture has it");
        let end = start + text[start..].find("}\n").expect("message closes") + 2;
        format!("{}{}", &text[..start], &text[end..])
    });
    Version::V99.load_schema(&dir).expect("loads");
    let done = EnterSceneDoneRsp {
        retcode: 1,
        ..EnterSceneDoneRsp::default()
    };
    assert_eq!(
        encode(Version::V99, done.clone()),
        (CmdId(104), vec![0x28, 0x01])
    );
    let decoded = Version::V99.decode(CmdId(104), &[0x28, 0x01]).unwrap();
    assert_eq!(decoded, done.into());
    assert_eq!(
        encode(Version::V99, ping()),
        (CmdId(101), vec![0x20, 0x96, 0x01])
    );
}

#[test]
fn installed_schema_moves_a_compiled_command_to_a_new_cmd_id_until_cleared() {
    let _turn = turn();
    let dir = edited_copy("v99", "moved", |text| {
        text.replace("(open_shen.cmd_id) = 101;", "(open_shen.cmd_id) = 150;")
    });
    Version::V99.load_schema(&dir).expect("loads");
    assert_eq!(Version::V99.cmd_id(MessageKind::PingReq), Some(CmdId(150)));
    assert_eq!(Version::V99.kind(CmdId(150)), Some(MessageKind::PingReq));
    assert_eq!(Version::V99.kind(CmdId(101)), None);
    assert_eq!(
        encode(Version::V99, ping()),
        (CmdId(150), vec![0x20, 0x96, 0x01])
    );
    let decoded = Version::V99.decode(CmdId(150), &[0x20, 0x96, 0x01]);
    assert_eq!(decoded.unwrap(), ping().into());

    Version::V99.clear_remaps();
    assert_eq!(Version::V99.cmd_id(MessageKind::PingReq), Some(CmdId(101)));
    assert_eq!(Version::V99.kind(CmdId(150)), None);
    assert_eq!(encode(Version::V99, ping()).0, CmdId(101));
}

#[test]
fn first_packet_candidates_follow_an_installed_cmd_table_until_cleared() {
    let _turn = turn();
    let dir = edited_copy("v99", "moved-first", |text| {
        text.replace("(open_shen.cmd_id) = 101;", "(open_shen.cmd_id) = 150;")
    });
    Version::V99.load_schema(&dir).expect("loads");
    assert_eq!(Version::first_packet_candidates(CmdId(150)), [Version::V99]);
    assert_eq!(Version::first_packet_candidates(CmdId(101)), [Version::V98]);

    Version::V99.clear_remaps();
    assert_eq!(Version::first_packet_candidates(CmdId(150)), []);
    assert!(Version::first_packet_candidates(CmdId(101)).contains(&Version::V99));
}

#[test]
fn installed_schema_keeps_the_compiled_cmd_id_of_a_command_it_strips() {
    let _turn = turn();
    let dir = edited_copy("v99", "stripped", |text| {
        text.replace("  option (open_shen.cmd_id) = 102;\n", "")
    });
    Version::V99.load_schema(&dir).expect("loads");
    assert_eq!(Version::V99.kind(CmdId(102)), Some(MessageKind::PingRsp));
    assert_eq!(Version::V99.cmd_id(MessageKind::PingRsp), Some(CmdId(102)));
    assert_eq!(encode(Version::V99, PingRsp::default()).0, CmdId(102));
}

#[test]
fn installed_cmd_table_hides_compiled_ids_it_moved_or_reassigned() {
    let _turn = turn();
    let dir = edited_copy("v99", "reassigned", |text| {
        text.replace("  option (open_shen.cmd_id) = 102;\n", "")
            .replace("(open_shen.cmd_id) = 104;", "(open_shen.cmd_id) = 102;")
    });
    Version::V99.load_schema(&dir).expect("loads");
    assert_eq!(
        Version::V99.kind(CmdId(102)),
        Some(MessageKind::EnterSceneDoneRsp)
    );
    assert_eq!(Version::V99.kind(CmdId(104)), None);
    assert!(matches!(
        Version::V99.decode(CmdId(104), &[0x28, 0x01]),
        Err(ProtoError::UnknownCmdId { .. })
    ));
    assert_eq!(Version::V99.cmd_id(MessageKind::PingRsp), None);
    let mut out = Vec::new();
    assert!(matches!(
        Version::V99.encode(&PingRsp::default().into(), &mut out),
        Err(ProtoError::NotInVersion { .. })
    ));
    let done = EnterSceneDoneRsp {
        retcode: 1,
        ..EnterSceneDoneRsp::default()
    };
    assert_eq!(
        encode(Version::V99, done.clone()),
        (CmdId(102), vec![0x28, 0x01])
    );
    let decoded = Version::V99.decode(CmdId(102), &[0x28, 0x01]).unwrap();
    assert_eq!(decoded, done.into());
}

#[test]
fn installed_schema_gives_a_missing_command_a_cmd_id() {
    let _turn = turn();
    assert_eq!(Version::V98.cmd_id(MessageKind::OnlyInV99Req), None);
    let dir = edited_copy("v98", "installed", |text| {
        text + "message OnlyInV99Req { option (open_shen.cmd_id) = 206; uint32 a = 3; }\n\
                message V98OnlyNotify { option (open_shen.cmd_id) = 209; uint32 b = 1; }\n"
    });
    let report = Version::V98.load_schema(&dir).expect("loads");
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.kind == DiagnosticKind::VersionOnlyCommand),
        "{report:?}"
    );

    let only = OnlyInV99Req {
        a: 5,
        ..OnlyInV99Req::default()
    };
    assert_eq!(
        Version::V98.cmd_id(MessageKind::OnlyInV99Req),
        Some(CmdId(206))
    );
    assert_eq!(
        Version::V98.kind(CmdId(206)),
        Some(MessageKind::OnlyInV99Req)
    );
    assert_eq!(
        encode(Version::V98, only.clone()),
        (CmdId(206), vec![0x18, 0x05])
    );
    let decoded = Version::V98.decode(CmdId(206), &[0x18, 0x05]).unwrap();
    assert_eq!(decoded, only.into());

    assert_eq!(Version::V98.kind(CmdId(209)), None);
    assert!(matches!(
        Version::V98.decode(CmdId(209), &[0x08, 0x01]),
        Err(ProtoError::UnknownCmdId { .. })
    ));
    let ping = PingReq {
        seq: 150,
        ..PingReq::default()
    };
    assert_eq!(encode(Version::V98, ping.clone()).0, CmdId(101));

    Version::V98.clear_remaps();
    assert_eq!(Version::V98.cmd_id(MessageKind::OnlyInV99Req), None);
    assert!(matches!(
        Version::V98.decode(CmdId(206), &[0x18, 0x05]),
        Err(ProtoError::UnknownCmdId { .. })
    ));
}

#[test]
fn installed_schema_renumbers_a_compiled_commands_field_until_cleared() {
    let _turn = turn();
    let dir = edited_copy("v99", "renumbered", |text| {
        text.replace("uint32 seq = 4;", "uint32 seq = 20;")
    });
    Version::V99.load_schema(&dir).expect("loads");
    let ping = PingReq {
        seq: 150,
        ..PingReq::default()
    };
    assert_eq!(
        encode(Version::V99, ping.clone()),
        (CmdId(101), vec![0xa0, 0x01, 0x96, 0x01])
    );
    let decoded = Version::V99.decode(CmdId(101), &[0xa0, 0x01, 0x96, 0x01]);
    assert_eq!(decoded.unwrap(), ping.clone().into());
    Version::V99.clear_remaps();
    assert_eq!(encode(Version::V99, ping).1, [0x20, 0x96, 0x01]);
}
