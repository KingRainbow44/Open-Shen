use std::io::BufRead;
use std::path::PathBuf;

use open_shen_proto::{FieldRemap, RemapError, Version};
use tracing::{info, warn};

pub(crate) const USAGE: &str = "proto remap <version> <Message>.<field>=<number> ...\n\
                                proto clear <version>\n\
                                proto load <version> <dir>";

/// Protobuf's largest field number; 0 would drop the field and anything above breaks its tag.
const MAX_FIELD_NUMBER: u32 = (1 << 29) - 1;

/// An operator's live protocol change; it lasts until the process restarts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProtoCommand {
    Remap {
        version: Version,
        entries: Vec<RemapEntry>,
    },
    /// Also drops a loaded schema.
    ClearRemaps { version: Version },
    /// `dir` is a path on the gate's host.
    LoadSchema { version: Version, dir: PathBuf },
}

/// A base message name, one of its field names and the wire number it moves to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemapEntry {
    pub message: String,
    pub field: String,
    pub number: u32,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ProtoOpError {
    #[error("no enabled version {0:?}")]
    UnknownVersion(String),
    #[error("remap: {0}")]
    Remap(#[from] RemapError),
    #[error("field number {0} is outside 1 to 2^29 - 1")]
    FieldNumber(u32),
    #[error("runtime schema loading is not built into this gate (feature runtime-schema)")]
    NotBuilt,
    #[error("usage:\n{USAGE}")]
    Usage,
}

/// Applies the command; `Ok` carries the load report's warnings, empty for the other two.
pub(crate) fn run_proto_command(command: &ProtoCommand) -> Result<Vec<String>, ProtoOpError> {
    match command {
        ProtoCommand::Remap { version, entries } => {
            if let Some(entry) = entries
                .iter()
                .find(|entry| !(1..=MAX_FIELD_NUMBER).contains(&entry.number))
            {
                return Err(ProtoOpError::FieldNumber(entry.number));
            }
            let remaps: Vec<FieldRemap<'_>> = entries
                .iter()
                .map(|entry| FieldRemap {
                    message: &entry.message,
                    field: &entry.field,
                    number: entry.number,
                })
                .collect();
            version.remap(&remaps)?;
            Ok(Vec::new())
        }
        ProtoCommand::ClearRemaps { version } => {
            version.clear_remaps();
            Ok(Vec::new())
        }
        ProtoCommand::LoadSchema { .. } => Err(ProtoOpError::NotBuilt),
    }
}

/// One stdin line in one of the `USAGE` forms.
pub(crate) fn parse_line(line: &str) -> Result<ProtoCommand, ProtoOpError> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let ["proto", action, name, ref rest @ ..] = words[..] else {
        return Err(ProtoOpError::Usage);
    };
    let version = || Version::from_name(name).ok_or(ProtoOpError::UnknownVersion(name.into()));
    match (action, rest) {
        ("remap", [_, ..]) => {
            let entries = rest
                .iter()
                .map(|text| parse_entry(text).ok_or(ProtoOpError::Usage))
                .collect::<Result<_, _>>()?;
            Ok(ProtoCommand::Remap {
                version: version()?,
                entries,
            })
        }
        ("clear", []) => Ok(ProtoCommand::ClearRemaps {
            version: version()?,
        }),
        ("load", [dir]) => Ok(ProtoCommand::LoadSchema {
            version: version()?,
            dir: dir.into(),
        }),
        _ => Err(ProtoOpError::Usage),
    }
}

/// `<Message>.<field>=<number>`.
fn parse_entry(text: &str) -> Option<RemapEntry> {
    let (path, number) = text.split_once('=')?;
    let (message, field) = path.split_once('.')?;
    Some(RemapEntry {
        message: message.into(),
        field: field.into(),
        number: number.parse().ok()?,
    })
}

/// Reads operator commands until end of input; Compose gives no stdin, so that ends at once.
pub(crate) fn read_commands(input: impl BufRead) {
    for line in input.lines() {
        let Ok(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        let outcome = parse_line(&line).and_then(|command| {
            let warnings = run_proto_command(&command)?;
            Ok((command, warnings))
        });
        match outcome {
            Ok((command, warnings)) => info!("{command:?} applied, warnings: {warnings:?}"),
            Err(ProtoOpError::Usage) => println!("usage:\n{USAGE}"),
            Err(error) => warn!("`{}` refused: {error}", line.trim()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use open_shen_proto::game::{EnterSceneDoneReq, PostEnterSceneReq};
    use open_shen_proto::{MessageKind, Packet};

    use super::*;

    /// Remaps are process-wide, so the tests that make them take turns.
    static REMAPS: Mutex<()> = Mutex::new(());

    /// Clears v72's remaps on drop, so a failed test leaves no remap behind for the others.
    struct RemapTurn {
        _turn: MutexGuard<'static, ()>,
    }

    impl Drop for RemapTurn {
        fn drop(&mut self) {
            v72().clear_remaps();
        }
    }

    fn remap_turn() -> RemapTurn {
        let turn = REMAPS.lock().unwrap_or_else(PoisonError::into_inner);
        RemapTurn { _turn: turn }
    }

    fn v72() -> Version {
        Version::V72
    }

    fn remap(message: &str, field: &str, number: u32) -> ProtoCommand {
        ProtoCommand::Remap {
            version: v72(),
            entries: vec![RemapEntry {
                message: message.into(),
                field: field.into(),
                number,
            }],
        }
    }

    /// The wire number of the first field `version` writes for `packet`.
    fn first_field_number(packet: &Packet) -> u64 {
        let mut body = Vec::new();
        v72().encode(packet, &mut body).unwrap();
        u64::from(body[0] >> 3)
    }

    #[test]
    fn remap_moves_a_field_for_the_named_version() {
        let _turn = remap_turn();
        let done = Packet::EnterSceneDoneReq(Box::new(EnterSceneDoneReq {
            enter_scene_token: 5,
            ..Default::default()
        }));
        let compiled = first_field_number(&done);
        assert_ne!(compiled, 15);
        let warnings = run_proto_command(&remap("EnterSceneDoneReq", "enter_scene_token", 15));
        assert_eq!(warnings, Ok(Vec::new()));
        assert_eq!(first_field_number(&done), 15);
        run_proto_command(&ProtoCommand::ClearRemaps { version: v72() }).unwrap();
        assert_eq!(first_field_number(&done), compiled);
    }

    #[test]
    fn clear_remaps_restores_the_compiled_numbers() {
        let _turn = remap_turn();
        let post = Packet::PostEnterSceneReq(Box::new(PostEnterSceneReq {
            enter_scene_token: 5,
            ..Default::default()
        }));
        let compiled = first_field_number(&post);
        run_proto_command(&remap("PostEnterSceneReq", "enter_scene_token", 14)).unwrap();
        assert_eq!(first_field_number(&post), 14);
        let cleared = run_proto_command(&ProtoCommand::ClearRemaps { version: v72() });
        assert_eq!(cleared, Ok(Vec::new()));
        assert_eq!(first_field_number(&post), compiled);
        assert_eq!(post.kind(), MessageKind::PostEnterSceneReq);
    }

    #[test]
    fn a_remap_of_an_unknown_field_is_refused() {
        let _turn = remap_turn();
        let result = run_proto_command(&remap("EnterSceneDoneReq", "no_such_field", 15));
        assert!(matches!(result, Err(ProtoOpError::Remap(_))));
    }

    #[test]
    fn a_remap_to_a_number_protobuf_cannot_carry_is_refused() {
        let _turn = remap_turn();
        for number in [0, 1 << 29] {
            let result =
                run_proto_command(&remap("EnterSceneDoneReq", "enter_scene_token", number));
            assert_eq!(result, Err(ProtoOpError::FieldNumber(number)));
        }
    }

    #[test]
    fn load_schema_without_the_runtime_schema_feature_is_refused() {
        let command = ProtoCommand::LoadSchema {
            version: v72(),
            dir: "proto".into(),
        };
        assert_eq!(run_proto_command(&command), Err(ProtoOpError::NotBuilt));
    }

    #[test]
    fn an_unknown_version_name_is_refused() {
        assert_eq!(
            parse_line("proto clear v99"),
            Err(ProtoOpError::UnknownVersion("v99".into()))
        );
    }

    #[test]
    fn stdin_line_parses_into_a_remap_command() {
        let command = parse_line("proto remap v72 PingReq.seq=9 PingReq.client_time=10").unwrap();
        let ProtoCommand::Remap { version, entries } = command else {
            panic!("not a remap");
        };
        assert_eq!(version, v72());
        let pairs: Vec<_> = entries
            .iter()
            .map(|entry| (entry.message.as_str(), entry.field.as_str(), entry.number))
            .collect();
        assert_eq!(
            pairs,
            [("PingReq", "seq", 9), ("PingReq", "client_time", 10)]
        );
        assert_eq!(
            parse_line("  proto clear v72 "),
            Ok(ProtoCommand::ClearRemaps { version: v72() })
        );
        assert_eq!(
            parse_line("proto load v72 /srv/v72"),
            Ok(ProtoCommand::LoadSchema {
                version: v72(),
                dir: "/srv/v72".into()
            })
        );
    }

    #[test]
    fn a_malformed_stdin_line_prints_the_usage() {
        for line in [
            "",
            "help",
            "proto",
            "proto remap v72",
            "proto remap v72 PingReq.seq",
            "proto remap v72 PingReq=9",
            "proto remap v72 PingReq.seq=x",
            "proto clear",
            "proto clear v72 extra",
            "proto load v72",
        ] {
            let error = parse_line(line).unwrap_err();
            assert_eq!(error, ProtoOpError::Usage, "{line:?}");
            assert!(error.to_string().contains("proto remap <version>"));
        }
    }

    #[test]
    fn read_commands_applies_each_line_until_the_end_of_input() {
        let _turn = remap_turn();
        let done = Packet::EnterSceneDoneReq(Box::new(EnterSceneDoneReq {
            enter_scene_token: 5,
            ..Default::default()
        }));
        let input = "nonsense\n\nproto remap v72 EnterSceneDoneReq.enter_scene_token=13\n";
        read_commands(input.as_bytes());
        assert_eq!(first_field_number(&done), 13);
    }
}
