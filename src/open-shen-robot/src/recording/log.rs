//! The gate's `log_packets` trace lines, read back into packets.

use open_shen_proto::Version;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    ClientToServer,
    ServerToClient,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LoggedBody {
    Json(String),
    Hex(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LoggedPacket {
    pub at: OffsetDateTime,
    pub session: u32,
    /// Absent on the lines before the gate picked one.
    pub version: Option<Version>,
    pub direction: Direction,
    pub kind: Option<String>,
    pub cmd_id: u16,
    /// An entry of the `UnionCmdNotify` logged just before it.
    pub union: bool,
    pub body: LoggedBody,
}

const CLIENT_PACKET: &str = ": client packet ";
const UNDECODABLE_CLIENT_PACKET: &str = ": undecodable client packet ";
const SERVER_PACKET: &str = ": server packet ";
const SESSION_ID: &str = "session{id=";
const SESSION_VERSION: &str = " version=";

/// One packet line, or None for any other line, a fan-out the gate could not decode included.
pub(crate) fn parse_line(line: &str) -> Option<LoggedPacket> {
    let (prefix, fields, direction) = split_message(line)?;
    let at = OffsetDateTime::parse(prefix.split(' ').next()?, &Rfc3339).ok()?;
    let session_start = prefix.find(SESSION_ID)? + SESSION_ID.len();
    let session = prefix[session_start..]
        .split([' ', '}'])
        .next()?
        .parse()
        .ok()?;
    let version = logged_version(prefix);

    let fields = parse_fields(fields)?;
    let field = |name: &str| {
        fields
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    };
    let body = match (field("body"), field("hex")) {
        (Some(json), _) => LoggedBody::Json(json.to_owned()),
        (None, Some(hex)) => LoggedBody::Hex(hex.to_owned()),
        (None, None) => return None,
    };

    Some(LoggedPacket {
        at,
        session,
        version,
        direction,
        kind: field("kind").map(str::to_owned),
        cmd_id: field("cmd_id")?.parse().ok()?,
        union: field("union") == Some("true"),
        body,
    })
}

/// `version=V73` on the session span, the codec's name in capitals.
fn logged_version(prefix: &str) -> Option<Version> {
    let (_, after) = prefix.split_once(SESSION_VERSION)?;
    let name = after.split([' ', '}']).next()?;

    Version::from_name(&name.to_ascii_lowercase())
}

fn split_message(line: &str) -> Option<(&str, &str, Direction)> {
    let markers = [
        (CLIENT_PACKET, Direction::ClientToServer),
        (UNDECODABLE_CLIENT_PACKET, Direction::ClientToServer),
        (SERVER_PACKET, Direction::ServerToClient),
    ];
    markers.into_iter().find_map(|(marker, direction)| {
        let at = line.find(marker)?;
        Some((&line[..at], &line[at + marker.len()..], direction))
    })
}

/// `key=value` pairs.
///
/// A quoted value is Rust `Debug` text, as tracing's text format writes it.
fn parse_fields(text: &str) -> Option<Vec<(&str, String)>> {
    let mut fields = Vec::new();
    let mut rest = text.trim_start();

    while !rest.is_empty() {
        let (key, after) = rest.split_once('=')?;
        let (value, after) = if let Some(quoted) = after.strip_prefix('"') {
            unquote(quoted)?
        } else {
            let end = after.find(' ').unwrap_or(after.len());
            (after[..end].to_owned(), &after[end..])
        };
        fields.push((key, value));
        rest = after.trim_start();
    }

    Some(fields)
}

/// Reads up to the closing quote.
///
/// Returns the text and what follows the quote.
fn unquote(text: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = text.char_indices();

    while let Some((at, character)) = chars.next() {
        match character {
            '"' => return Some((out, &text[at + 1..])),
            '\\' => out.push(unescape(&mut chars)?),
            _ => out.push(character),
        }
    }

    None
}

fn unescape(chars: &mut std::str::CharIndices<'_>) -> Option<char> {
    let escaped = match chars.next()?.1 {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        '0' => '\0',
        'u' => {
            let mut hex = String::new();
            chars.next().filter(|(_, open)| *open == '{')?;
            for (_, digit) in chars.by_ref() {
                if digit == '}' {
                    break;
                }
                hex.push(digit);
            }
            char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?
        }
        other => other,
    };

    Some(escaped)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENT: &str = r#"2026-12-03T19:34:23.216531Z DEBUG session{id=1 conv=1834093349 trace=7663907743523813530 version=V72 uid=100000009}: open_shen_gate::session::inbound: client packet dir="C>S" kind=EnterSceneReadyReq cmd_id=5046 len=4 union=false body="{\"enter_scene_token\":3170}""#;
    const SERVER: &str = r#"2026-12-03T19:32:12.667019Z DEBUG session{id=18 conv=449496601 trace=7931560118333703108 version=V72 uid=100000012}: open_shen_gate::session::outbound: server packet dir="S>C" kind=WorldPlayerRTTNotify cmd_id=28137 len=9 head_seq=239 body="{\"player_rtt_list\":[{\"uid\":100000012,\"rtt\":1}]}""#;
    const FIRST: &str = r#"2026-12-03T19:34:20.808704Z DEBUG session{id=7 conv=1834093349 trace=7663907743523813530}: open_shen_gate::session::inbound: client packet dir="C>S" kind=GetPlayerTokenReq cmd_id=24604 len=4 union=false body="{\"lang\":1}""#;
    const UNDECODABLE: &str = r#"2026-12-03T19:34:23.216531Z DEBUG session{id=1 conv=1 trace=2 version=V72 uid=100000009}: open_shen_gate::session::inbound: undecodable client packet dir="C>S" cmd_id=9999 len=2 union=true hex="0801""#;

    #[test]
    fn a_client_packet_line_reads_back_with_its_body_unescaped() {
        let packet = parse_line(CLIENT).unwrap();
        assert_eq!(packet.session, 1);
        assert_eq!(packet.version, Some(Version::V72));
        assert_eq!(packet.direction, Direction::ClientToServer);
        assert_eq!(packet.kind.as_deref(), Some("EnterSceneReadyReq"));
        assert_eq!(packet.cmd_id, 5046);
        assert!(!packet.union);
        assert_eq!(
            packet.body,
            LoggedBody::Json(r#"{"enter_scene_token":3170}"#.into())
        );
        assert_eq!(packet.at.microsecond(), 216_531);
    }

    #[test]
    fn a_server_packet_line_reads_back_with_its_kind() {
        let packet = parse_line(SERVER).unwrap();
        assert_eq!(packet.session, 18);
        assert_eq!(packet.direction, Direction::ServerToClient);
        assert_eq!(packet.kind.as_deref(), Some("WorldPlayerRTTNotify"));
        assert_eq!(
            packet.body,
            LoggedBody::Json(r#"{"player_rtt_list":[{"uid":100000012,"rtt":1}]}"#.into())
        );
    }

    #[test]
    fn the_first_packet_reads_before_the_session_has_a_version() {
        let packet = parse_line(FIRST).unwrap();
        assert_eq!(packet.session, 7);
        assert_eq!(packet.version, None);
        assert_eq!(packet.kind.as_deref(), Some("GetPlayerTokenReq"));
    }

    #[test]
    fn an_undecodable_union_entry_keeps_its_hex() {
        let packet = parse_line(UNDECODABLE).unwrap();
        assert_eq!(packet.kind, None);
        assert!(packet.union);
        assert_eq!(packet.body, LoggedBody::Hex("0801".into()));
    }

    #[test]
    fn debug_escapes_inside_a_body_are_undone() {
        let line = CLIENT.replace(
            r#"body="{\"enter_scene_token\":3170}""#,
            r#"body="x\\\"y\u{e9}\n""#,
        );
        let packet = parse_line(&line).unwrap();
        assert_eq!(packet.body, LoggedBody::Json("x\\\"y\u{e9}\n".into()));
    }

    #[test]
    fn other_lines_are_not_packets() {
        assert_eq!(parse_line("2026-12-03T19:34:23Z INFO gate: bound"), None);
        assert_eq!(parse_line(""), None);
    }
}
