use std::io::BufRead;
use std::path::{Path, PathBuf};

#[cfg(feature = "runtime-schema")]
use open_shen_proto::LoadError;
use open_shen_proto::{FieldRemap, RemapError, Version};
use open_shen_transport::catalogue::gate;
use open_shen_transport::proto::{
    ProtoClearRemapsReq, ProtoClearRemapsRsp, ProtoLoadSchemaReq, ProtoLoadSchemaRsp,
    ProtoRemapReq, ProtoRemapRsp,
};
use open_shen_transport::{Broker, BrokerError, Delivery, Service};
use open_shen_types::Retcode;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

pub(crate) const USAGE: &str = "proto remap <version> <Message>.<field>=<number> ...\n\
                                proto clear <version>\n\
                                proto load <version> <dir>";

/// Protobuf's largest field number.
///
/// 0 would drop the field and anything above breaks its tag.
const MAX_FIELD_NUMBER: u32 = (1 << 29) - 1;

/// An operator's live protocol change.
///
/// It lasts until the process restarts.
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

#[derive(Debug, thiserror::Error)]
pub(crate) enum ProtoOpError {
    #[error("no enabled version {0:?}")]
    UnknownVersion(String),
    #[error(transparent)]
    Remap(#[from] RemapError),
    #[error("field number {0} is outside 1 to 2^29 - 1")]
    FieldNumber(u32),
    #[cfg(feature = "runtime-schema")]
    #[error(transparent)]
    Load(#[from] LoadError),
    #[cfg(not(feature = "runtime-schema"))]
    #[error("runtime schema loading is not built into this gate (feature runtime-schema)")]
    NotBuilt,
    #[error("usage:\n{USAGE}")]
    Usage,
}

/// Applies one live protocol change.
///
/// `Ok` carries the load report's warnings, empty for the other two.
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
        ProtoCommand::LoadSchema { version, dir } => load_schema(*version, dir),
    }
}

#[cfg(feature = "runtime-schema")]
fn load_schema(version: Version, dir: &Path) -> Result<Vec<String>, ProtoOpError> {
    let report = version.load_schema(dir)?;
    Ok(report.warnings.iter().map(ToString::to_string).collect())
}

#[cfg(not(feature = "runtime-schema"))]
fn load_schema(_version: Version, _dir: &Path) -> Result<Vec<String>, ProtoOpError> {
    Err(ProtoOpError::NotBuilt)
}

/// The three `R.gate.{id}.proto.*` rpcs of this gate.
pub(crate) struct ProtoService {
    remap: Service<ProtoRemapReq, ProtoRemapRsp>,
    clear: Service<ProtoClearRemapsReq, ProtoClearRemapsRsp>,
    load: Service<ProtoLoadSchemaReq, ProtoLoadSchemaRsp>,
}

impl ProtoService {
    pub(crate) async fn serve(broker: &Broker) -> Result<Self, BrokerError> {
        let id = broker.identity().id;
        let remap = broker.route_to(&gate::PROTO_REMAP, id);
        let clear = broker.route_to(&gate::PROTO_CLEAR_REMAPS, id);
        let load = broker.route_to(&gate::PROTO_LOAD_SCHEMA, id);

        Ok(Self {
            remap: broker.serve(&remap, Delivery::Fanout).await?,
            clear: broker.serve(&clear, Delivery::Fanout).await?,
            load: broker.serve(&load, Delivery::Fanout).await?,
        })
    }

    /// Answers until `stop`.
    ///
    /// A load parses files, so each command runs on a blocking thread.
    pub(crate) async fn run(mut self, stop: CancellationToken) {
        loop {
            let replied = tokio::select! {
                () = stop.cancelled() => return,
                request = self.remap.next() => {
                    let Some(request) = request else { return };
                    let outcome = run_requested(remap_command(&request.message)).await;
                    let reply = ProtoRemapRsp {
                        retcode: outcome.retcode,
                        error: outcome.error,
                        ..ProtoRemapRsp::default()
                    };

                    request.reply(&reply).await
                }
                request = self.clear.next() => {
                    let Some(request) = request else { return };

                    let command = version_named(&request.message.version)
                        .map(|version| ProtoCommand::ClearRemaps { version });
                    let outcome = run_requested(command).await;
                    let reply = ProtoClearRemapsRsp {
                        retcode: outcome.retcode,
                        error: outcome.error,
                        ..ProtoClearRemapsRsp::default()
                    };

                    request.reply(&reply).await
                }
                request = self.load.next() => {
                    let Some(request) = request else { return };

                    let message = &request.message;
                    let command = version_named(&message.version).map(|version| {
                        ProtoCommand::LoadSchema { version, dir: PathBuf::from(&message.dir) }
                    });
                    let outcome = run_requested(command).await;
                    let reply = ProtoLoadSchemaRsp {
                        retcode: outcome.retcode,
                        error: outcome.error,
                        warnings: outcome.warnings,
                        ..ProtoLoadSchemaRsp::default()
                    };

                    request.reply(&reply).await
                }
            };

            if let Err(error) = replied {
                debug!("proto operation reply failed: {error}");
            }
        }
    }
}

/// A command's result as reply fields.
struct Outcome {
    retcode: i32,
    error: String,
    warnings: Vec<String>,
}

async fn run_requested(command: Result<ProtoCommand, ProtoOpError>) -> Outcome {
    let ran = tokio::task::spawn_blocking(move || {
        let command = command.inspect_err(|error| {
            info!("proto operation refused from the broker: {error}");
        })?;
        let result = run_proto_command(&command);
        match &result {
            Ok(warnings) => info!(
                "{command:?} applied from the broker, {} warnings",
                warnings.len()
            ),
            Err(error) => info!("{command:?} refused from the broker: {error}"),
        }

        result
    })
    .await;

    let result = match ran {
        Ok(result) => result.map_err(|error| error.to_string()),
        Err(error) => {
            warn!("proto operation task failed: {error}");
            Err("The command task failed on the gate. The gate log has the reason.".to_owned())
        }
    };

    match result {
        Ok(warnings) => Outcome {
            retcode: Retcode::SUCC.0,
            error: String::new(),
            warnings,
        },
        Err(error) => Outcome {
            retcode: Retcode::FAIL.0,
            error,
            warnings: Vec::new(),
        },
    }
}

fn version_named(name: &str) -> Result<Version, ProtoOpError> {
    Version::from_name(name).ok_or_else(|| ProtoOpError::UnknownVersion(name.to_owned()))
}

fn remap_command(request: &ProtoRemapReq) -> Result<ProtoCommand, ProtoOpError> {
    let entries = request
        .entries
        .iter()
        .map(|entry| RemapEntry {
            message: entry.message.clone(),
            field: entry.field.clone(),
            number: entry.number,
        })
        .collect();
    Ok(ProtoCommand::Remap { version: version_named(&request.version)?, entries })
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
            Ok(ProtoCommand::Remap { version: version()?, entries })
        }
        ("clear", []) => Ok(ProtoCommand::ClearRemaps { version: version()? }),
        ("load", [dir]) => Ok(ProtoCommand::LoadSchema { version: version()?, dir: dir.into() }),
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

/// Reads operator commands until end of input.
///
/// Compose gives no stdin, so that ends at once.
pub(crate) fn read_commands(input: impl BufRead) {
    for line in input.lines() {
        let Ok(line) = line else {
            break;
        };

        if line.trim().is_empty() {
            continue;
        }

        #[cfg(feature = "plugins")]
        if let Some(replies) = crate::plugin::console_line(&line) {
            for reply in replies {
                println!("{reply}");
            }
            continue;
        }

        let outcome = parse_line(&line).and_then(|command| {
            let warnings = run_proto_command(&command)?;
            Ok((command, warnings))
        });

        match outcome {
            Ok((command, warnings)) => info!("{command:?} applied, warnings: {warnings:?}"),
            Err(ProtoOpError::Usage) => {
                println!("usage:\n{USAGE}");
                #[cfg(feature = "plugins")]
                println!("{}", crate::plugin::console_usage());
            }
            Err(error) => warn!("`{}` refused: {error}", line.trim()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use open_shen_proto::game::{EnterSceneDoneReq, PostEnterSceneReq};
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_transport::proto::FieldRemapEntry;
    use open_shen_transport::{Context, InProcessBus, ServerId, ServiceKind};

    use super::*;
    use crate::routing::testing::{GATE, broker};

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
        assert!(warnings.unwrap().is_empty());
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
        assert!(cleared.unwrap().is_empty());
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
            assert!(
                matches!(result, Err(ProtoOpError::FieldNumber(refused)) if refused == number),
                "{result:?}"
            );
        }
    }

    #[cfg(not(feature = "runtime-schema"))]
    #[test]
    fn load_schema_without_the_runtime_schema_feature_is_refused() {
        let command = ProtoCommand::LoadSchema { version: v72(), dir: "proto".into() };
        let result = run_proto_command(&command);
        assert!(matches!(result, Err(ProtoOpError::NotBuilt)), "{result:?}");
    }

    #[cfg(feature = "runtime-schema")]
    #[test]
    fn load_schema_returns_the_report_warnings() {
        let _turn = remap_turn();
        let dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/open-shen-proto/v72/proto"
        );
        let command = ProtoCommand::LoadSchema { version: v72(), dir: dir.into() };
        let warnings = run_proto_command(&command).unwrap();
        assert!(
            warnings.iter().any(|line| line.contains("FieldMissing")),
            "{warnings:?}"
        );
        let missing = ProtoCommand::LoadSchema { version: v72(), dir: "no/such/dir".into() };
        let result = run_proto_command(&missing);
        assert!(matches!(result, Err(ProtoOpError::Load(_))), "{result:?}");
    }

    #[test]
    fn an_unknown_version_name_is_refused() {
        let result = parse_line("proto clear v99");
        assert!(
            matches!(&result, Err(ProtoOpError::UnknownVersion(name)) if name == "v99"),
            "{result:?}"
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
            parse_line("  proto clear v72 ").unwrap(),
            ProtoCommand::ClearRemaps { version: v72() }
        );
        assert_eq!(
            parse_line("proto load v72 /srv/v72").unwrap(),
            ProtoCommand::LoadSchema { version: v72(), dir: "/srv/v72".into() }
        );
    }

    #[test]
    fn a_remap_request_maps_to_a_remap_command() {
        let request = ProtoRemapReq {
            version: "v72".into(),
            entries: vec![FieldRemapEntry {
                message: "PingReq".into(),
                field: "seq".into(),
                number: 9,
                ..FieldRemapEntry::default()
            }],
            ..ProtoRemapReq::default()
        };
        assert_eq!(remap_command(&request).unwrap(), remap("PingReq", "seq", 9));
    }

    #[tokio::test]
    async fn broker_requests_for_an_unknown_version_are_answered_fail() {
        let bus = InProcessBus::new();
        let gate_broker = broker(&bus, ServiceKind::Gate, GATE);
        let service = ProtoService::serve(&gate_broker).await.unwrap();
        let stop = CancellationToken::new();
        let served = tokio::spawn(service.run(stop.clone()));
        let node = broker(&bus, ServiceKind::Node, ServerId::new(1).unwrap());
        let context = Context::new_trace();

        let remap = ProtoRemapReq { version: "v99".into(), ..ProtoRemapReq::default() };
        let route = node.route_to(&gate::PROTO_REMAP, GATE);
        let reply = node.request(&route, &remap, &context).await.unwrap();
        assert_eq!(reply.retcode, Retcode::FAIL.0);
        assert!(reply.error.contains("v99"), "{}", reply.error);

        let clear = ProtoClearRemapsReq {
            version: "v99".into(),
            ..ProtoClearRemapsReq::default()
        };
        let route = node.route_to(&gate::PROTO_CLEAR_REMAPS, GATE);
        let reply = node.request(&route, &clear, &context).await.unwrap();
        assert_eq!(reply.retcode, Retcode::FAIL.0);

        let load = ProtoLoadSchemaReq {
            version: "v99".into(),
            dir: "proto".into(),
            ..ProtoLoadSchemaReq::default()
        };
        let route = node.route_to(&gate::PROTO_LOAD_SCHEMA, GATE);
        let reply = node.request(&route, &load, &context).await.unwrap();
        assert_eq!(reply.retcode, Retcode::FAIL.0);
        assert!(reply.warnings.is_empty());

        stop.cancel();
        served.await.unwrap();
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
            assert!(matches!(error, ProtoOpError::Usage), "{line:?}");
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
