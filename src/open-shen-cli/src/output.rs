use std::env;
use std::ffi::OsStr;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use open_shen_admin_api::v1;
use open_shen_commands::Reply as Styled;
use open_shen_commands::render::{self, ColorDepth};
use open_shen_commands::text::counted;
use open_shen_commands::{Status, Style, Text};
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
    /// The page, then the uid filter and the limit it was asked with.
    DeadOps(v1::ListDeadOpsReply, Option<u32>, u32),
    DeadOp(v1::DeadOpJson),
    /// The reply, then the uid and seq of the dead op it replayed.
    Replayed(v1::ReplayDeadOpReply, u32, u64),
    Audit(v1::ListAuditReply),
    ApiKeyCreated(v1::CreateApiKeyReply),
    ApiKeys(v1::ListApiKeysReply),
    /// A call that answers nothing, with the sentence saying what it changed.
    Done(v1::Empty, String),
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
    /// `color` applies to a command's styled lines only.
    pub fn render(&self, output: Output, color: Option<ColorDepth>) -> String {
        match output {
            Output::Json => self.json(),
            Output::Text => self.lines(color).join("\n"),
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
            Self::DeadOps(reply, ..) => serde_json::to_string_pretty(reply),
            Self::DeadOp(reply) => serde_json::to_string_pretty(reply),
            Self::Replayed(reply, ..) => serde_json::to_string_pretty(reply),
            Self::Audit(reply) => serde_json::to_string_pretty(reply),
            Self::ApiKeyCreated(reply) => serde_json::to_string_pretty(reply),
            Self::ApiKeys(reply) => serde_json::to_string_pretty(reply),
            Self::Done(reply, _) => serde_json::to_string_pretty(reply),
        };

        json.expect("generated messages always serialize")
    }

    fn lines(&self, color: Option<ColorDepth>) -> Vec<String> {
        match self {
            Self::Account(reply) => reply.account.iter().map(account_line).collect(),
            Self::Players(reply) => reply.players.iter().map(player_line).collect(),
            Self::Status(reply) => reply.players.iter().map(presence_line).collect(),
            Self::Op(reply) => op_lines(reply, color),
            Self::Servers(reply) => reply.servers.iter().map(server_line).collect(),
            Self::Exported(export, file) => vec![export_line(export, file)],
            Self::Imported(uid, reply) => {
                vec![format!(
                    "Imported player {uid} with data version {}.",
                    reply.data_version
                )]
            }
            Self::Standing(reply) => vec![standing_line(reply)],
            Self::Replaced(reply) if reply.changed == 0 => {
                vec!["No account held that permission set, so nothing changed.".to_owned()]
            }
            Self::Replaced(reply) => vec![format!(
                "Replaced the permission set on {}.",
                counted(reply.changed.into(), "account", "accounts")
            )],
            Self::GlobalMail(reply) => vec![format!("Sent global mail {}.", reply.id)],
            Self::DeadOps(reply, uid, limit) => dead_page(reply, *uid, *limit),
            Self::DeadOp(reply) => vec![reply.json.clone()],
            Self::Replayed(reply, uid, seq) => vec![replayed_line(reply, *uid, *seq)],
            Self::Audit(reply) if reply.rows.is_empty() => vec!["No audit rows match.".to_owned()],
            Self::Audit(reply) => reply.rows.iter().map(audit_line).collect(),
            Self::ApiKeyCreated(reply) => {
                let name = reply.api_key.as_ref().map_or("", |key| key.name.as_str());
                vec![
                    format!("Created API key {name}. It is shown only this once:"),
                    reply.key.clone(),
                ]
            }
            Self::ApiKeys(reply) if reply.api_keys.is_empty() => vec!["No API keys.".to_owned()],
            Self::ApiKeys(reply) => reply.api_keys.iter().map(api_key_line).collect(),
            Self::Done(_, done) => vec![done.clone()],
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
    let blocks = counted(
        i64::try_from(blocks.len()).unwrap_or(i64::MAX),
        "block",
        "blocks",
    );

    format!(
        "Exported player {uid} at data version {data_version}, with {blocks}, to {}.",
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
fn dead_page(reply: &v1::ListDeadOpsReply, uid: Option<u32>, limit: u32) -> Vec<String> {
    if reply.ops.is_empty() {
        return vec!["No dead ops match.".to_owned()];
    }

    let mut lines: Vec<String> = reply.ops.iter().map(dead_line).collect();

    if let Some(last) = reply.ops.last()
        && reply.ops.len() == limit as usize
    {
        let filter = uid.map(|uid| format!(" --uid {uid}")).unwrap_or_default();
        let (after_uid, after_seq) = (last.uid, last.seq);
        lines.push(format!(
            "There may be more dead ops. For the next page, run open-shen-cli offline-op dead \
             list{filter} --limit {limit} --after-uid {after_uid} --after-seq {after_seq} with \
             the same global options."
        ));
    }

    lines
}

fn replayed_line(reply: &v1::ReplayDeadOpReply, uid: u32, seq: u64) -> String {
    let change = reply.seq;
    match reply.duplicate {
        true => format!("Dead op {seq} for player {uid} is already queued as change {change}."),
        false => format!("Queued dead op {seq} again as change {change} for player {uid}."),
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

fn api_key_line(key: &v1::ApiKey) -> String {
    let v1::ApiKey { name, created_at_ms, created_by } = key;
    format!("{name}  {created_at_ms}  {created_by}")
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

/// How many colors `stream` takes, or `None` for plain text.
pub fn color(stream: &impl IsTerminal) -> Option<ColorDepth> {
    if !stream.is_terminal() {
        return None;
    }

    color_depth(
        env::var_os("NO_COLOR").as_deref(),
        env::var_os("TERM").as_deref(),
        env::var_os("COLORTERM").as_deref(),
    )
}

/// `NO_COLOR` counts only when set to something, as no-color.org asks.
fn color_depth(
    no_color: Option<&OsStr>,
    term: Option<&OsStr>,
    colorterm: Option<&OsStr>,
) -> Option<ColorDepth> {
    let no_color = no_color.is_some_and(|value| !value.is_empty());
    if no_color || term.is_some_and(|term| term == "dumb") {
        return None;
    }

    let true_color = colorterm.is_some_and(|value| value == "truecolor" || value == "24bit");

    Some(if true_color {
        ColorDepth::TrueColor
    } else {
        ColorDepth::Indexed
    })
}

/// A reply in color when the terminal takes it, else plain with `Error: ` and carets.
pub fn styled(reply: &Styled, color: Option<ColorDepth>) -> Vec<String> {
    match color {
        Some(depth) => render::ansi(reply, depth),
        None => printable(render::plain(reply).iter().map(String::as_str)),
    }
}

/// The styled lines when there is color and the server sent them, else the plain ones.
pub fn op_lines(reply: &v1::OpReply, color: Option<ColorDepth>) -> Vec<String> {
    if color.is_none() || reply.styled.is_empty() {
        return printable(reply.output.iter().flat_map(|output| output.lines()));
    }

    let lines = reply.styled.iter().map(styled_text).collect();
    let reply = Styled {
        status: status(reply.status()),
        lines,
        breaks: Vec::new(),
    };

    styled(&reply, color)
}

/// An admin server older than the status sends none, which reads as success.
fn status(status: v1::CommandStatus) -> Status {
    match status {
        v1::CommandStatus::Unspecified | v1::CommandStatus::Success => Status::Success,
        v1::CommandStatus::Info => Status::Info,
        v1::CommandStatus::Warning => Status::Warning,
        v1::CommandStatus::Error => Status::Error,
    }
}

/// A player's name in a reply must not clear the screen, color or not.
fn printable<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    lines.map(render::without_controls).collect()
}

fn styled_text(line: &v1::StyledLine) -> Text {
    let mut text = Text::new();
    for span in &line.spans {
        text.push(style(span.style()), &span.text);
    }

    text
}

/// An unset or unknown style reads as plain.
fn style(style: v1::TextStyle) -> Style {
    match style {
        v1::TextStyle::Unspecified | v1::TextStyle::Plain => Style::Plain,
        v1::TextStyle::Muted => Style::Muted,
        v1::TextStyle::Heading => Style::Heading,
        v1::TextStyle::Command => Style::Command,
        v1::TextStyle::Argument => Style::Argument,
        v1::TextStyle::Value => Style::Value,
        v1::TextStyle::Player => Style::Player,
        v1::TextStyle::Success => Style::Success,
        v1::TextStyle::Warning => Style::Warning,
        v1::TextStyle::Error => Style::Error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(lines: &[&str]) -> Reply {
        Reply::Op(v1::OpReply {
            output: lines.iter().map(|line| (*line).to_owned()).collect(),
            ..v1::OpReply::default()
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

        let json: serde_json::Value =
            serde_json::from_str(&reply.render(Output::Json, None)).unwrap();

        assert_eq!(json["players"][0]["uid"], 100_000_001);
        assert_eq!(json["players"][0]["nickname"], "Traveler");
        assert_eq!(json["players"][0]["data_version"], 4);
    }

    #[test]
    fn a_created_api_key_prints_its_key_on_a_line_of_its_own() {
        let created = Reply::ApiKeyCreated(v1::CreateApiKeyReply {
            api_key: Some(v1::ApiKey { name: "site".to_owned(), ..v1::ApiKey::default() }),
            key: "osk_secret".to_owned(),
        });

        assert_eq!(
            created.render(Output::Text, None),
            "Created API key site. It is shown only this once:\nosk_secret"
        );
    }

    #[test]
    fn api_keys_list_one_per_line() {
        let key = v1::ApiKey {
            name: "site".to_owned(),
            created_at_ms: 5,
            created_by: "ops".to_owned(),
        };
        let listed = Reply::ApiKeys(v1::ListApiKeysReply { api_keys: vec![key] });
        let none = Reply::ApiKeys(v1::ListApiKeysReply::default());

        assert_eq!(listed.render(Output::Text, None), "site  5  ops");
        assert_eq!(none.render(Output::Text, None), "No API keys.");
    }

    #[test]
    fn json_output_of_a_call_that_answers_nothing_is_an_empty_object() {
        let done = Reply::Done(
            v1::Empty {},
            "Cleared the maintenance of region dev.".to_owned(),
        );

        assert_eq!(done.render(Output::Json, None), "{}");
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

        assert_eq!(
            reply.render(Output::Text, None),
            "100000001  Traveler  60  4"
        );
        assert_eq!(
            op(&["gave", "done"]).render(Output::Text, None),
            "gave\ndone"
        );
    }

    #[test]
    fn color_is_off_for_no_color_or_a_dumb_terminal_and_true_color_on_colorterm() {
        let os = |value: &'static str| Some(OsStr::new(value));

        assert_eq!(
            color_depth(None, os("xterm"), None),
            Some(ColorDepth::Indexed)
        );
        assert_eq!(
            color_depth(None, os("xterm"), os("truecolor")),
            Some(ColorDepth::TrueColor)
        );
        assert_eq!(
            color_depth(None, None, os("24bit")),
            Some(ColorDepth::TrueColor)
        );
        assert_eq!(color_depth(os("1"), os("xterm"), os("truecolor")), None);
        assert_eq!(color_depth(None, os("dumb"), os("truecolor")), None);
        assert_eq!(color_depth(os(""), None, None), Some(ColorDepth::Indexed));
    }

    #[test]
    fn a_command_reply_prints_its_styled_lines_in_color_and_its_plain_ones_without() {
        let span =
            |text: &str, style| v1::StyledSpan { text: text.to_owned(), style: style as i32 };
        let reply = Reply::Op(v1::OpReply {
            output: vec!["Gave 10 Mora.".to_owned()],
            styled: vec![v1::StyledLine {
                spans: vec![
                    span("Gave ", v1::TextStyle::Plain),
                    span("10", v1::TextStyle::Value),
                    span(" Mora.", v1::TextStyle::Plain),
                ],
            }],
            status: v1::CommandStatus::Info.into(),
        });

        let colored = reply.render(Output::Text, Some(ColorDepth::TrueColor));

        assert_eq!(colored, "Gave \x1b[38;2;158;123;224m10\x1b[0m Mora.");
        assert_eq!(reply.render(Output::Text, None), "Gave 10 Mora.");
    }

    #[test]
    fn an_error_reply_is_tinted_in_color_and_keeps_its_prefix_without() {
        let span =
            |text: &str, style| v1::StyledSpan { text: text.to_owned(), style: style as i32 };
        let reply = Reply::Op(v1::OpReply {
            output: vec!["Error: No snow.".to_owned()],
            styled: vec![v1::StyledLine {
                spans: vec![span("No snow.", v1::TextStyle::Plain)],
            }],
            status: v1::CommandStatus::Error.into(),
        });

        let colored = reply.render(Output::Text, Some(ColorDepth::TrueColor));

        assert_eq!(colored, "\x1b[38;2;224;72;58mNo snow.\x1b[0m");
        assert_eq!(reply.render(Output::Text, None), "Error: No snow.");
    }

    #[test]
    fn a_reply_without_styled_lines_prints_its_plain_ones_on_a_terminal_too() {
        let colored = op(&["Gave 10 Mora."]).render(Output::Text, Some(ColorDepth::Indexed));

        assert_eq!(colored, "Gave 10 Mora.");
    }

    #[test]
    fn plain_reply_lines_lose_their_control_characters() {
        let reply = op(&["Lumine\x1b[2J\tjoined.\nSecond line."]);
        let refused = Styled::error("No player is called \"\x1b[2J\".");

        assert_eq!(
            reply.render(Output::Text, None),
            "Lumine\u{fffd}[2J joined.\nSecond line."
        );
        assert_eq!(
            styled(&refused, None),
            ["Error: No player is called \"\u{fffd}[2J\"."]
        );
    }

    #[test]
    fn every_api_style_reads_as_the_style_of_its_name() {
        for expected in Style::ALL {
            let name = format!("TEXT_STYLE_{}", expected.name().to_ascii_uppercase());
            let api = v1::TextStyle::from_str_name(&name).expect("the API names every style");

            assert_eq!(style(api), expected, "{name}");
        }
        assert_eq!(style(v1::TextStyle::Unspecified), Style::Plain);
    }

    #[test]
    fn a_plain_error_reply_starts_with_its_prefix_and_a_colored_one_without() {
        let reply = Styled::error("No command is called \"gvie\".");

        assert_eq!(
            styled(&reply, None),
            ["Error: No command is called \"gvie\"."]
        );
        assert_eq!(
            styled(&reply, Some(ColorDepth::TrueColor)),
            ["\x1b[38;2;224;72;58mNo command is called \"gvie\".\x1b[0m"]
        );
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

        let text = reply.render(Output::Text, None);
        let json: serde_json::Value =
            serde_json::from_str(&reply.render(Output::Json, None)).unwrap();

        assert_eq!(
            text,
            "Exported player 100000001 at data version 4, with 3 blocks, to save.bin."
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
        let full = Reply::DeadOps(v1::ListDeadOpsReply { ops: vec![op(3), op(4)] }, Some(7), 2);
        let unfiltered = Reply::DeadOps(v1::ListDeadOpsReply { ops: vec![op(3)] }, None, 1);
        let short = Reply::DeadOps(v1::ListDeadOpsReply { ops: vec![op(3)] }, None, 2);

        assert_eq!(
            full.render(Output::Text, None),
            "7  3  kind 6  parked at 20  gone\n7  4  kind 6  parked at 20  gone\n\
             There may be more dead ops. For the next page, run open-shen-cli offline-op dead \
             list --uid 7 --limit 2 --after-uid 7 --after-seq 4 with the same global options."
        );
        assert!(unfiltered.render(Output::Text, None).ends_with(
            "dead list --limit 1 --after-uid 7 --after-seq 3 with the same global options."
        ));
        assert_eq!(
            short.render(Output::Text, None),
            "7  3  kind 6  parked at 20  gone"
        );
        let empty = Reply::DeadOps(v1::ListDeadOpsReply { ops: Vec::new() }, None, 2);
        assert_eq!(empty.render(Output::Text, None), "No dead ops match.");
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
            reply.render(Output::Text, None),
            "1800000000000  token ops  kick  dev  100000001  ok"
        );
        let empty = Reply::Audit(v1::ListAuditReply { rows: Vec::new() });
        assert_eq!(empty.render(Output::Text, None), "No audit rows match.");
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
            reply.render(Output::Text, None),
            "1800000000000  token ops  grant_items  dev  100000001  ok  typed: give 202 1  \
             ran: give @100000001 202 1"
        );
    }
}
