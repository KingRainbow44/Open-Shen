use std::path::{Path, PathBuf};

use open_shen_admin_api::v1;
use tonic::Code;

use crate::args::Output;

/// What one call answered, printed as text lines or as the reply message in JSON.
#[derive(Debug)]
pub enum Reply {
    Account(v1::AccountReply),
    Players(v1::FindPlayersReply),
    Status(v1::PlayerStatusReply),
    Op(v1::OpReply),
    Servers(v1::ListServersReply),
    /// The export as written to the file.
    Exported(v1::PlayerExport, PathBuf),
    Imported(u32, v1::ImportPlayerReply),
    Standing(v1::PlayerStandingReply),
    Replaced(v1::ReplacePermissionsReply),
    GlobalMail(v1::GlobalMailReply),
    /// The page and the limit it was asked with.
    DeadOps(v1::ListDeadOpsReply, u32),
    DeadOp(v1::DeadOpJson),
    Replayed(v1::ReplayDeadOpReply),
    Audit(v1::ListAuditReply),
    Empty(v1::Empty),
}

/// Usage errors are clap's own exit 2.
pub const USAGE: u8 = 2;

/// 1 a server error, 3 not allowed, 4 not reached.
pub fn exit_code(code: Code) -> u8 {
    match code {
        Code::Ok => 0,
        Code::Unauthenticated | Code::PermissionDenied => 3,
        Code::Unavailable | Code::DeadlineExceeded => 4,
        _ => 1,
    }
}

impl Reply {
    pub fn render(&self, output: Output) -> String {
        match output {
            Output::Json => self.json(),
            Output::Text => self.lines().join("\n"),
        }
    }

    fn json(&self) -> String {
        let json = match self {
            Self::Account(reply) => serde_json::to_string_pretty(reply),
            Self::Players(reply) => serde_json::to_string_pretty(reply),
            Self::Status(reply) => serde_json::to_string_pretty(reply),
            Self::Op(reply) => serde_json::to_string_pretty(reply),
            Self::Servers(reply) => serde_json::to_string_pretty(reply),
            Self::Exported(export, _) => serde_json::to_string_pretty(&ExportSummary::of(export)),
            Self::Imported(_, reply) => serde_json::to_string_pretty(reply),
            Self::Standing(reply) => serde_json::to_string_pretty(reply),
            Self::Replaced(reply) => serde_json::to_string_pretty(reply),
            Self::GlobalMail(reply) => serde_json::to_string_pretty(reply),
            Self::DeadOps(reply, _) => serde_json::to_string_pretty(reply),
            Self::DeadOp(reply) => serde_json::to_string_pretty(reply),
            Self::Replayed(reply) => serde_json::to_string_pretty(reply),
            Self::Audit(reply) => serde_json::to_string_pretty(reply),
            Self::Empty(reply) => serde_json::to_string_pretty(reply),
        };

        json.expect("generated messages always serialize")
    }

    fn lines(&self) -> Vec<String> {
        match self {
            Self::Account(reply) => reply.account.iter().map(account_line).collect(),
            Self::Players(reply) => reply.players.iter().map(player_line).collect(),
            Self::Status(reply) => reply.players.iter().map(presence_line).collect(),
            Self::Op(reply) => reply.output.clone(),
            Self::Servers(reply) => reply.servers.iter().map(server_line).collect(),
            Self::Exported(export, file) => vec![export_line(export, file)],
            Self::Imported(uid, reply) => {
                vec![format!(
                    "imported {uid}, data version {}",
                    reply.data_version
                )]
            }
            Self::Standing(reply) => vec![standing_line(reply)],
            Self::Replaced(reply) => vec![format!("{} accounts changed", reply.changed)],
            Self::GlobalMail(reply) => vec![format!("global mail {} sent", reply.id)],
            Self::DeadOps(reply, limit) => dead_page(reply, *limit),
            Self::DeadOp(reply) => vec![reply.json.clone()],
            Self::Replayed(reply) => vec![replayed_line(reply)],
            Self::Audit(reply) => reply.rows.iter().map(audit_line).collect(),
            Self::Empty(_) => vec!["ok".to_owned()],
        }
    }
}

/// The export without its blobs, which belong in the file and not on a terminal.
#[derive(serde::Serialize)]
struct ExportSummary {
    uid: u32,
    data_version: u32,
    nickname: String,
    level: u32,
    blocks: usize,
    exported_at_ms: u64,
}

impl ExportSummary {
    fn of(export: &v1::PlayerExport) -> Self {
        Self {
            uid: export.uid,
            data_version: export.data_version,
            nickname: export.nickname.clone(),
            level: export.level,
            blocks: export.blocks.len(),
            exported_at_ms: export.exported_at_ms,
        }
    }
}

fn export_line(export: &v1::PlayerExport, file: &Path) -> String {
    let v1::PlayerExport { uid, data_version, blocks, .. } = export;
    let count = blocks.len();

    format!(
        "exported {uid} at data version {data_version} with {count} blocks to {}",
        file.display()
    )
}

fn standing_line(standing: &v1::PlayerStandingReply) -> String {
    let v1::PlayerStandingReply {
        uid,
        banned_until_ms,
        deleted_at_ms,
        purge_after_ms,
    } = standing;
    format!(
        "{uid}  banned until {banned_until_ms}  deleted at {deleted_at_ms}  \
         purge after {purge_after_ms}"
    )
}

fn dead_line(op: &v1::DeadOp) -> String {
    let v1::DeadOp { uid, seq, kind, reason, parked_at_ms, .. } = op;
    format!("{uid}  {seq}  kind {kind}  parked at {parked_at_ms}  {reason}")
}

/// A full page may have more after it, so its last row is printed as the next cursor.
fn dead_page(reply: &v1::ListDeadOpsReply, limit: u32) -> Vec<String> {
    let mut lines: Vec<String> = reply.ops.iter().map(dead_line).collect();

    if let Some(last) = reply.ops.last()
        && reply.ops.len() == limit as usize
    {
        let (uid, seq) = (last.uid, last.seq);
        lines.push(format!("more: --after-uid {uid} --after-seq {seq}"));
    }

    lines
}

fn replayed_line(reply: &v1::ReplayDeadOpReply) -> String {
    match reply.duplicate {
        true => format!("already queued as seq {}", reply.seq),
        false => format!("queued as seq {}", reply.seq),
    }
}

/// A command line's row ends with the line as typed, then as the game ran it.
fn audit_line(row: &v1::AuditRow) -> String {
    let v1::AuditRow {
        at_ms,
        caller,
        op,
        region,
        target_uid,
        outcome,
        line,
        canonical_line,
        ..
    } = row;
    let mut printed = format!("{at_ms}  {caller}  {op}  {region}  {target_uid}  {outcome}");
    if !line.is_empty() {
        printed.push_str(&format!("  typed: {line}"));
    }
    if !canonical_line.is_empty() {
        printed.push_str(&format!("  ran: {canonical_line}"));
    }

    printed
}

fn account_line(account: &v1::Account) -> String {
    let v1::Account {
        account_id,
        username,
        permissions,
        banned_until_ms,
        deleted_at_ms,
        ..
    } = account;
    format!(
        "{account_id}  {username}  [{permissions}]  banned until {banned_until_ms}  \
         deleted at {deleted_at_ms}"
    )
}

fn player_line(row: &v1::PlayerRow) -> String {
    let v1::PlayerRow { uid, nickname, level, data_version, .. } = row;
    format!("{uid}  {nickname}  {level}  {data_version}")
}

fn presence_line(presence: &v1::PlayerPresence) -> String {
    let state = match presence.state() {
        v1::PresenceState::Online => "online",
        v1::PresenceState::SaveWait => "saving",
        v1::PresenceState::Offline => "offline",
        v1::PresenceState::Unspecified => "logging in",
    };
    let v1::PlayerPresence { uid, game_id, gate_id, .. } = presence;

    format!("{uid}  {state}  game {game_id}  gate {gate_id}")
}

fn server_line(server: &v1::Server) -> String {
    let v1::Server { kind, id, load, max_load, state } = server;
    format!("{kind} {id}  {state}  load {load}/{max_load}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(lines: &[&str]) -> Reply {
        Reply::Op(v1::OpReply {
            output: lines.iter().map(|line| (*line).to_owned()).collect(),
            styled: Vec::new(),
        })
    }

    #[test]
    fn json_output_is_the_reply_message() {
        let reply = Reply::Players(v1::FindPlayersReply {
            players: vec![v1::PlayerRow {
                uid: 100_000_001,
                nickname: "Traveler".to_owned(),
                level: 60,
                data_version: 4,
                ..v1::PlayerRow::default()
            }],
        });

        let json: serde_json::Value = serde_json::from_str(&reply.render(Output::Json)).unwrap();

        assert_eq!(json["players"][0]["uid"], 100_000_001);
        assert_eq!(json["players"][0]["nickname"], "Traveler");
        assert_eq!(json["players"][0]["data_version"], 4);
    }

    #[test]
    fn text_output_is_one_line_per_result() {
        let reply = Reply::Players(v1::FindPlayersReply {
            players: vec![v1::PlayerRow {
                uid: 100_000_001,
                nickname: "Traveler".to_owned(),
                level: 60,
                data_version: 4,
                ..v1::PlayerRow::default()
            }],
        });

        assert_eq!(reply.render(Output::Text), "100000001  Traveler  60  4");
        assert_eq!(op(&["gave", "done"]).render(Output::Text), "gave\ndone");
    }

    #[test]
    fn exit_codes_follow_the_status_table() {
        let cases = [
            (Code::Ok, 0),
            (Code::InvalidArgument, 1),
            (Code::NotFound, 1),
            (Code::FailedPrecondition, 1),
            (Code::Internal, 1),
            (Code::Unauthenticated, 3),
            (Code::PermissionDenied, 3),
            (Code::Unavailable, 4),
            (Code::DeadlineExceeded, 4),
        ];
        for (code, exit) in cases {
            assert_eq!(exit_code(code), exit, "{code:?}");
        }
    }

    #[test]
    fn an_export_prints_without_its_blobs() {
        let export = v1::PlayerExport {
            format: 1,
            uid: 100_000_001,
            data_version: 4,
            nickname: "Traveler".to_owned(),
            player_blob: vec![7; 64],
            blocks: vec![v1::ExportBlock::default(); 3],
            ..v1::PlayerExport::default()
        };
        let reply = Reply::Exported(export, PathBuf::from("save.bin"));

        let text = reply.render(Output::Text);
        let json: serde_json::Value = serde_json::from_str(&reply.render(Output::Json)).unwrap();

        assert_eq!(
            text,
            "exported 100000001 at data version 4 with 3 blocks to save.bin"
        );
        assert_eq!(json["blocks"], 3);
        assert!(json.get("player_blob").is_none());
    }

    #[test]
    fn a_full_dead_page_ends_with_the_next_cursor() {
        let op = |seq| v1::DeadOp {
            uid: 7,
            seq,
            kind: 6,
            reason: "gone".to_owned(),
            parked_at_ms: 20,
            ..v1::DeadOp::default()
        };
        let full = Reply::DeadOps(v1::ListDeadOpsReply { ops: vec![op(3), op(4)] }, 2);
        let short = Reply::DeadOps(v1::ListDeadOpsReply { ops: vec![op(3)] }, 2);

        assert_eq!(
            full.render(Output::Text),
            "7  3  kind 6  parked at 20  gone\n7  4  kind 6  parked at 20  gone\n\
             more: --after-uid 7 --after-seq 4"
        );
        assert_eq!(
            short.render(Output::Text),
            "7  3  kind 6  parked at 20  gone"
        );
    }

    #[test]
    fn audit_rows_print_one_line_each() {
        let reply = Reply::Audit(v1::ListAuditReply {
            rows: vec![v1::AuditRow {
                id: 3,
                at_ms: 1_800_000_000_000,
                caller: "token ops".to_owned(),
                op: "kick".to_owned(),
                region: "dev".to_owned(),
                target_uid: 100_000_001,
                outcome: "ok".to_owned(),
                ..v1::AuditRow::default()
            }],
        });

        assert_eq!(
            reply.render(Output::Text),
            "1800000000000  token ops  kick  dev  100000001  ok"
        );
    }

    #[test]
    fn a_command_rows_lines_follow_its_outcome() {
        let reply = Reply::Audit(v1::ListAuditReply {
            rows: vec![v1::AuditRow {
                at_ms: 1_800_000_000_000,
                caller: "token ops".to_owned(),
                op: "grant_items".to_owned(),
                region: "dev".to_owned(),
                target_uid: 100_000_001,
                outcome: "ok".to_owned(),
                line: "give 202 1".to_owned(),
                canonical_line: "give @100000001 202 1".to_owned(),
                ..v1::AuditRow::default()
            }],
        });

        assert_eq!(
            reply.render(Output::Text),
            "1800000000000  token ops  grant_items  dev  100000001  ok  typed: give 202 1  \
             ran: give @100000001 202 1"
        );
    }
}
