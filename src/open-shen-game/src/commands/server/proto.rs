//! `proto remap|clear|load`: live protocol changes sent to every gate of the region.

use open_shen_commands::{ArgType, Args, CommandDef, Failure, arg, command, literal};
use open_shen_transport::admin::{AdminNode, ProtoOp};
use open_shen_transport::proto::{
    FieldRemapEntry, ProtoClearRemapsReq, ProtoLoadSchemaReq, ProtoRemapReq,
};

use crate::commands::line::handler::Handler;

const REMAP_EXAMPLE: &str = "SceneEntityInfo.entity_id=9";

pub(in crate::commands) fn proto() -> CommandDef<Handler> {
    let version = || arg("version", ArgType::word("<version>"));
    let entries = ArgType::repeat(ArgType::word("<Message>.<field>=<number>"), 1);

    // Each subcommand takes its admin API node, so `admin.proto` alone runs none.
    command("proto", "admin.proto")
        .summary("Change how the region's gates read a protocol version until they restart.")
        .then(
            literal("remap")
                .grant(AdminNode::ProtoRemap.as_str())
                .summary("Move message fields to other wire numbers.")
                .then(version().then(arg("entries", entries).runs(Handler::Proto(remap_op)))),
        )
        .then(
            literal("clear")
                .grant(AdminNode::ProtoRemap.as_str())
                .summary("Drop a version's remaps and its loaded schema.")
                .then(version().runs(Handler::Proto(clear_op))),
        )
        .then(
            literal("load")
                .grant(AdminNode::ProtoSchema.as_str())
                .summary("Load a version's schema from a folder on the gate hosts.")
                .then(
                    version()
                        .then(arg("dir", ArgType::word("<dir>")).runs(Handler::Proto(load_op))),
                ),
        )
}

fn remap_op(args: &Args) -> Result<ProtoOp, Failure> {
    let entries = args
        .strs("entries")?
        .into_iter()
        .map(remap_entry)
        .collect::<Result<_, _>>()?;

    Ok(ProtoOp::Remap(ProtoRemapReq {
        version: args.str("version")?.to_owned(),
        entries,
        ..ProtoRemapReq::default()
    }))
}

fn clear_op(args: &Args) -> Result<ProtoOp, Failure> {
    Ok(ProtoOp::ClearRemaps(ProtoClearRemapsReq {
        version: args.str("version")?.to_owned(),
        ..ProtoClearRemapsReq::default()
    }))
}

fn load_op(args: &Args) -> Result<ProtoOp, Failure> {
    Ok(ProtoOp::LoadSchema(ProtoLoadSchemaReq {
        version: args.str("version")?.to_owned(),
        dir: args.str("dir")?.to_owned(),
        ..ProtoLoadSchemaReq::default()
    }))
}

/// `<Message>.<field>=<number>`, split at the last dot as the CLI does.
fn remap_entry(word: &str) -> Result<FieldRemapEntry, Failure> {
    let malformed = || {
        Failure::invalid(format!(
            "\"{word}\" is not a remap. Write it as <Message>.<field>=<number>, as in \
             {REMAP_EXAMPLE}."
        ))
    };
    let (path, number) = word.split_once('=').ok_or_else(malformed)?;
    let (message, field) = path.rsplit_once('.').ok_or_else(malformed)?;
    if message.is_empty() || field.is_empty() {
        return Err(malformed());
    }

    Ok(FieldRemapEntry {
        message: message.to_owned(),
        field: field.to_owned(),
        number: number.parse().map_err(|_| malformed())?,
        ..FieldRemapEntry::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{
        Ran, assert_canonical_round_trips, line_required, refused, run, run_as,
    };

    const LINES: [&str; 4] = [
        "proto remap v72 SceneEntityInfo.entity_id=9 Outer.Inner.uid=3",
        "proto clear v72",
        "proto load v72 /srv/schemas",
        r#"proto load v72 "/srv/my schemas""#,
    ];

    fn built(line: &str) -> ProtoOp {
        match run(proto(), line) {
            Ran::Proto(op) => op,
            Ran::Refused(lines) => panic!("{line} was refused: {lines:?}"),
            _ => panic!("{line} made no gate change"),
        }
    }

    fn entry(message: &str, field: &str, number: u32) -> FieldRemapEntry {
        FieldRemapEntry {
            message: message.to_owned(),
            field: field.to_owned(),
            number,
            ..FieldRemapEntry::default()
        }
    }

    #[test]
    fn proto_lines_build_the_gate_requests_the_admin_api_sends() {
        let remap = ProtoOp::Remap(ProtoRemapReq {
            version: "v72".to_owned(),
            entries: vec![
                entry("SceneEntityInfo", "entity_id", 9),
                entry("Outer.Inner", "uid", 3),
            ],
            ..ProtoRemapReq::default()
        });
        let clear = ProtoOp::ClearRemaps(ProtoClearRemapsReq {
            version: "v72".to_owned(),
            ..ProtoClearRemapsReq::default()
        });
        let load = |dir: &str| {
            ProtoOp::LoadSchema(ProtoLoadSchemaReq {
                version: "v72".to_owned(),
                dir: dir.to_owned(),
                ..ProtoLoadSchemaReq::default()
            })
        };

        assert_eq!(built(LINES[0]), remap);
        assert_eq!(built(LINES[1]), clear);
        assert_eq!(built("PROTO CLEAR v72"), clear);
        assert_eq!(built(LINES[2]), load("/srv/schemas"));
        assert_eq!(built(LINES[3]), load("/srv/my schemas"));
    }

    #[test]
    fn a_malformed_remap_is_refused_with_its_form() {
        for bad in [
            "entity_id=9",
            "Info.entity_id",
            ".entity_id=9",
            "Info.=9",
            "Info.id=x",
        ] {
            assert_eq!(
                refused(proto(), &format!("proto remap v72 {bad}")),
                format!(
                    "Error: \"{bad}\" is not a remap. Write it as <Message>.<field>=<number>, as \
                     in {REMAP_EXAMPLE}."
                )
            );
        }

        for line in [
            "proto remap v72",
            "proto clear",
            "proto load v72",
            "proto clear v72 x",
        ] {
            assert!(refused(proto(), line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn each_subcommand_needs_the_admin_api_node_of_its_request_alone() {
        for line in LINES {
            let api = AdminNode::proto(&built(line)).as_str();
            assert_eq!(line_required(proto(), line), [api], "{line}");
        }

        let runs = |held: &str, line: &str| matches!(run_as(proto(), held, line), Ran::Proto(_));
        for line in &LINES[..2] {
            assert!(runs("admin.proto.remap", line), "{line}");
            assert!(!runs("admin.proto.schema", line), "{line}");
        }
        assert!(runs("admin.proto.schema", LINES[2]));
        assert!(!runs("admin.proto.remap", LINES[2]));
        for line in LINES {
            assert!(runs("admin.proto.*", line), "{line}");
            assert!(!runs("admin.proto", line), "{line}");
        }
    }

    #[test]
    fn proto_lines_round_trip_through_their_canonical_form() {
        assert_canonical_round_trips(vec![proto()], &LINES);
    }
}
